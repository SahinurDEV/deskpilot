//! UI Automation on its own thread. If an application hangs, the thread is
//! abandoned and the next call starts a new one.

use crate::desktop::hwnd;
use crate::os_error;
use dp_core::geometry::Rect;
use dp_core::platform::{Element, UiTree, WindowId};
use dp_core::{Error, Result};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::Duration;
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
    pub(crate) fn call<T: Send + 'static>(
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

pub(crate) struct Tree {
    pub(crate) automation: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    on_screen: IUIAutomationCondition,
    ids: HashMap<Vec<i32>, u64>,
    pub(crate) known: HashMap<u64, IUIAutomationElement>,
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
                UIA_ProcessIdPropertyId,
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
            })
        };
        setup().map_err(os_error("UI Automation setup"))
    }

    fn elements(&mut self, window: WindowId) -> Result<Vec<Element>> {
        if self.known.len() > MAX_REMEMBERED {
            self.known.clear();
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
                && let Some(e) = self.describe(e)
            {
                elements.push(e);
            }
        }
        Ok(elements)
    }

    /// Reads the cached properties, so this makes no cross-process calls.
    pub(crate) fn describe(&mut self, e: IUIAutomationElement) -> Option<Element> {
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
            // SAFETY: see above.
            pid: unsafe { e.CachedProcessId() }.unwrap_or(0) as u32,
        };
        self.known.insert(element.id, e);
        Some(element)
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
}
