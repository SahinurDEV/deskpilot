//! UI Automation on its own thread. If an application hangs, the thread is
//! abandoned and the next call starts a new one.

use crate::desktop::hwnd;
use crate::os_error;
use dp_core::geometry::{Point, Rect};
use dp_core::platform::{Element, UiTree, WindowId};
use dp_core::{Error, Result};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::Duration;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Variant::{VARIANT, VT_ARRAY, VT_BSTR, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Interface};

const CALL_TIMEOUT: Duration = Duration::from_millis(2500);
/// UI Automation's own limit, shorter so that it usually acts first.
const PROVIDER_TIMEOUT_MS: u32 = 1500;
/// Never read more than this from one window.
const MAX_READ: i32 = 3000;
const MAX_REMEMBERED: usize = 20_000;

/// Unique across threads: an id from an abandoned thread is never reused.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

type Job = Box<dyn FnOnce(&mut Tree) + Send>;

#[derive(Default)]
pub struct Automation {
    worker: Mutex<Option<mpsc::Sender<Job>>>,
}

impl Automation {
    fn call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Tree) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (tx, rx) = mpsc::channel();
        let job: Job = Box::new(move |tree| {
            // The caller may have given up already.
            let _ = tx.send(work(tree));
        });
        let mut slot = self.worker.lock().unwrap_or_else(PoisonError::into_inner);
        let worker = slot.get_or_insert_with(start_worker);
        if worker.send(job).is_err() {
            *slot = None;
            return Err(Error::Timeout("UI Automation"));
        }
        match rx.recv_timeout(CALL_TIMEOUT) {
            Ok(result) => result,
            Err(_) => {
                *slot = None;
                Err(Error::Timeout("the application's accessibility interface"))
            }
        }
    }
}

fn start_worker() -> mpsc::Sender<Job> {
    let (tx, rx) = mpsc::channel::<Job>();
    std::thread::spawn(move || {
        // SAFETY: first COM call on this new thread; paired below.
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
            return; // callers see a closed channel
        }
        if let Ok(mut tree) = Tree::new() {
            for job in rx {
                job(&mut tree);
            }
        }
        // SAFETY: balances CoInitializeEx; `tree` is already dropped.
        unsafe { CoUninitialize() };
    });
    tx
}

struct Tree {
    automation: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    on_screen: IUIAutomationCondition,
    ids: HashMap<Vec<i32>, u64>,
    known: HashMap<u64, IUIAutomationElement>,
    windows: HashMap<u64, WindowId>,
}

impl Tree {
    fn new() -> Result<Self> {
        // SAFETY: COM is initialised on this thread; the rest are method
        // calls on live COM objects.
        let setup = || unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(newer) = automation.cast::<IUIAutomation2>() {
                newer.SetConnectionTimeout(PROVIDER_TIMEOUT_MS)?;
                newer.SetTransactionTimeout(PROVIDER_TIMEOUT_MS)?;
            }
            let cache = automation.CreateCacheRequest()?;
            for property in [
                UIA_RuntimeIdPropertyId,
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_ValueValuePropertyId,
                UIA_ToggleToggleStatePropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
                UIA_ExpandCollapseExpandCollapseStatePropertyId,
            ] {
                cache.AddProperty(property)?;
            }
            let visible =
                automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &false.into())?;
            let on_screen =
                automation.CreateAndCondition(&automation.ControlViewCondition()?, &visible)?;
            Ok(Self {
                automation,
                cache,
                on_screen,
                ids: HashMap::new(),
                known: HashMap::new(),
                windows: HashMap::new(),
            })
        };
        setup().map_err(os_error("UI Automation setup"))
    }

    fn elements(&mut self, window: WindowId) -> Result<Vec<Element>> {
        if self.known.len() > MAX_REMEMBERED {
            self.known.clear();
            self.windows.clear();
            self.ids.clear();
        }
        // SAFETY: method calls on live COM objects; a stale window handle
        // gives an error. Everything needed arrives in this one round trip.
        let (found, count) = unsafe {
            let root = self
                .automation
                .ElementFromHandle(hwnd(window))
                .map_err(os_error("ElementFromHandle"))?;
            let found = root
                .FindAllBuildCache(TreeScope_Descendants, &self.on_screen, &self.cache)
                .map_err(os_error("FindAllBuildCache"))?;
            let count = found.Length().map_err(os_error("Length"))?;
            (found, count.min(MAX_READ))
        };
        let mut elements = Vec::with_capacity(count as usize);
        for i in 0..count {
            // SAFETY: `i` is below the length reported above.
            if let Ok(e) = unsafe { found.GetElement(i) }
                && let Some(mut e) = self.describe(e)
            {
                e.window = window;
                self.windows.insert(e.id, window);
                elements.push(e);
            }
        }
        Ok(elements)
    }

    /// Reads the cached properties, so this makes no cross-process calls.
    fn describe(&mut self, e: IUIAutomationElement) -> Option<Element> {
        // SAFETY (whole function): getters on a live COM object whose cache
        // holds these properties; missing ones are errors, handled per field.
        let flag = |p| bool::try_from(&property(&e, p)?).ok();
        let number = |p| i32::try_from(&property(&e, p)?).ok();
        let is_password = flag(UIA_IsPasswordPropertyId).unwrap_or(false);
        let value = (!is_password)
            .then(|| string(&property(&e, UIA_ValueValuePropertyId)?))
            .flatten();
        // SAFETY: see above.
        let r = unsafe { e.CachedBoundingRectangle() }.ok()?;
        let element = Element {
            id: self.id_of(&e)?,
            // SAFETY: see above.
            role: role_name(unsafe { e.CachedControlType() }.ok()?),
            // SAFETY: see above.
            name: unsafe { e.CachedName() }
                .map(|n| text(&n))
                .unwrap_or_default(),
            value,
            is_password,
            disabled: flag(UIA_IsEnabledPropertyId) == Some(false),
            focused: flag(UIA_HasKeyboardFocusPropertyId).unwrap_or(false),
            checked: number(UIA_ToggleToggleStatePropertyId).map(|s| s != ToggleState_Off.0),
            selected: flag(UIA_SelectionItemIsSelectedPropertyId).unwrap_or(false),
            expanded: number(UIA_ExpandCollapseExpandCollapseStatePropertyId)
                .filter(|s| *s != ExpandCollapseState_LeafNode.0)
                .map(|s| s != ExpandCollapseState_Collapsed.0),
            bounds: Rect::new(r.left, r.top, r.right, r.bottom),
            window: 0,
        };
        self.known.insert(element.id, e);
        Some(element)
    }

    fn refresh(&mut self, id: u64) -> Option<Element> {
        // SAFETY: a method call on a live COM object. It fails if the element
        // no longer exists.
        let fresh = unsafe { self.known.get(&id)?.BuildUpdatedCache(&self.cache) }.ok()?;
        let mut element = self.describe(fresh)?;
        element.window = self.windows.get(&id).copied().unwrap_or(0);
        // A recycled control now shows something else.
        (element.id == id).then_some(element)
    }

    fn invoke(&self, id: u64) -> bool {
        let Some(e) = self.known.get(&id) else {
            return false;
        };
        // SAFETY: method calls on live COM objects.
        let pressed = unsafe {
            e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .and_then(|p| p.Invoke())
        };
        pressed
            // SAFETY: see above.
            .or_else(|_| unsafe {
                e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .and_then(|p| p.Toggle())
            })
            // SAFETY: see above.
            .or_else(|_| unsafe {
                e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .and_then(|p| p.Select())
            })
            // SAFETY: see above.
            .or_else(|_| unsafe {
                e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                )
                .and_then(|p| {
                    if p.CurrentExpandCollapseState()? == ExpandCollapseState_Collapsed {
                        p.Expand()
                    } else {
                        p.Collapse()
                    }
                })
            })
            .is_ok()
    }

    fn set_value(&self, id: u64, text: &str) -> bool {
        let Some(e) = self.known.get(&id) else {
            return false;
        };
        // SAFETY: method calls on live COM objects.
        unsafe {
            e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|p| {
                    let _ = e.SetFocus(); // some controls commit only then
                    p.SetValue(&BSTR::from(text))
                })
        }
        .is_ok()
    }

    fn id_of(&mut self, e: &IUIAutomationElement) -> Option<u64> {
        let runtime_id = self.runtime_id(&property(e, UIA_RuntimeIdPropertyId)?)?;
        let fresh = || NEXT_ID.fetch_add(1, Ordering::Relaxed);
        Some(*self.ids.entry(runtime_id).or_insert_with(fresh))
    }

    fn runtime_id(&self, value: &VARIANT) -> Option<Vec<i32>> {
        if value.vt() != (VT_ARRAY | VT_I4) {
            return None;
        }
        let mut data = std::ptr::null_mut();
        // SAFETY: the type was checked, so the union holds an array of i32,
        // owned by `value`. The converted copy is freed below.
        unsafe {
            let array = value.Anonymous.Anonymous.Anonymous.parray;
            let len = self
                .automation
                .IntSafeArrayToNativeArray(array, &mut data)
                .ok()?;
            let id = std::slice::from_raw_parts(data, len.max(0) as usize).to_vec();
            CoTaskMemFree(Some(data.cast()));
            Some(id)
        }
    }
}

fn text(s: &BSTR) -> String {
    String::from_utf16_lossy(s)
}

fn string(value: &VARIANT) -> Option<String> {
    (value.vt() == VT_BSTR).then(|| {
        // SAFETY: the type was checked, so the union holds a string.
        let s = unsafe { &value.Anonymous.Anonymous.Anonymous.bstrVal };
        text(s)
    })
}

/// A cached property, or `None` where the element does not support it.
fn property(e: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> Option<VARIANT> {
    // SAFETY: a getter on a live COM object. `true` asks for a marker instead
    // of a default value, and the marker does not convert to any plain type.
    unsafe { e.GetCachedPropertyValueEx(id, true) }.ok()
}

#[allow(non_upper_case_globals)] // names come from the Windows headers
fn role_name(id: UIA_CONTROLTYPE_ID) -> &'static str {
    match id {
        UIA_ButtonControlTypeId => "button",
        UIA_CalendarControlTypeId => "calendar",
        UIA_CheckBoxControlTypeId => "check",
        UIA_ComboBoxControlTypeId => "combo",
        UIA_EditControlTypeId => "edit",
        UIA_HyperlinkControlTypeId => "link",
        UIA_ImageControlTypeId => "image",
        UIA_ListItemControlTypeId | UIA_DataItemControlTypeId => "item",
        UIA_ListControlTypeId | UIA_DataGridControlTypeId => "list",
        UIA_MenuControlTypeId | UIA_MenuBarControlTypeId => "menu",
        UIA_MenuItemControlTypeId => "menuitem",
        UIA_ProgressBarControlTypeId => "progress",
        UIA_RadioButtonControlTypeId => "radio",
        UIA_ScrollBarControlTypeId => "scrollbar",
        UIA_SliderControlTypeId => "slider",
        UIA_SpinnerControlTypeId => "spinner",
        UIA_StatusBarControlTypeId => "status",
        UIA_TabControlTypeId => "tabs",
        UIA_TabItemControlTypeId => "tab",
        UIA_TextControlTypeId => "text",
        UIA_ToolBarControlTypeId => "toolbar",
        UIA_ToolTipControlTypeId => "tooltip",
        UIA_TreeControlTypeId => "tree",
        UIA_TreeItemControlTypeId => "treeitem",
        UIA_GroupControlTypeId => "group",
        UIA_DocumentControlTypeId => "document",
        UIA_SplitButtonControlTypeId => "splitbutton",
        UIA_WindowControlTypeId => "window",
        UIA_PaneControlTypeId => "pane",
        UIA_HeaderControlTypeId | UIA_HeaderItemControlTypeId => "header",
        UIA_TableControlTypeId => "table",
        UIA_TitleBarControlTypeId => "titlebar",
        UIA_SeparatorControlTypeId | UIA_ThumbControlTypeId => "group",
        _ => "custom",
    }
}

impl UiTree for Automation {
    fn elements(&self, window: WindowId) -> Result<Vec<Element>> {
        self.call(move |tree| tree.elements(window))
    }

    fn refresh(&self, id: u64) -> Result<Option<Element>> {
        self.call(move |tree| Ok(tree.refresh(id)))
    }

    fn at_point(&self, at: Point) -> Result<Option<Element>> {
        self.call(move |tree| {
            let point = POINT { x: at.x, y: at.y };
            // SAFETY: a method call on live COM objects.
            let found = unsafe {
                tree.automation
                    .ElementFromPointBuildCache(point, &tree.cache)
            };
            Ok(found.ok().and_then(|e| tree.describe(e)))
        })
    }

    fn focused(&self) -> Result<Option<Element>> {
        self.call(|tree| {
            // SAFETY: a method call on live COM objects.
            let found = unsafe { tree.automation.GetFocusedElementBuildCache(&tree.cache) };
            Ok(found.ok().and_then(|e| tree.describe(e)))
        })
    }

    fn invoke(&self, id: u64) -> Result<bool> {
        self.call(move |tree| Ok(tree.invoke(id)))
    }

    fn set_value(&self, id: u64, text: &str) -> Result<bool> {
        let text = text.to_owned();
        self.call(move |tree| Ok(tree.set_value(id, &text)))
    }

    fn reveal(&self, id: u64) -> Result<()> {
        self.call(move |tree| {
            if let Some(e) = tree.known.get(&id) {
                // SAFETY: method calls on live COM objects. Containers that
                // cannot scroll leave the element where it is.
                let _ = unsafe {
                    e.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
                        .and_then(|p| p.ScrollIntoView())
                };
            }
            Ok(())
        })
    }
}
