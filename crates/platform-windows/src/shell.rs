//! Finding and starting programs through the Windows shell.

use crate::os_error;
use dp_core::platform::App;
use dp_core::{Error, Result};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
    SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

/// Runs shell code on a thread of its own, as many extensions need one.
fn on_shell_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    std::thread::spawn(move || {
        // SAFETY: first COM call on this new thread; paired below.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(os_error("CoInitializeEx"))?;
        let result = work();
        // SAFETY: balances CoInitializeEx; `work` dropped its COM objects.
        unsafe { CoUninitialize() };
        result
    })
    .join()
    .unwrap_or(Err(Error::Timeout("the Windows shell")))
}

fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: a method call on a live COM object; the returned string is
    // NUL-terminated and freed after copying.
    unsafe {
        let text = item.GetDisplayName(kind).ok()?;
        let copy = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        Some(copy)
    }
}

/// Everything the Start menu can launch.
fn installed_apps() -> Result<Vec<App>> {
    // SAFETY: method calls on live COM objects; `next` lives through each.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
            .map_err(os_error("SHGetKnownFolderItem"))?;
        let items: IEnumShellItems = folder
            .BindToHandler(None, &BHID_EnumItems)
            .map_err(os_error("BindToHandler"))?;
        let mut apps = Vec::new();
        loop {
            let mut next = [None];
            let mut count = 0;
            let more = items.Next(&mut next, Some(&mut count));
            let [Some(item)] = next else { break };
            if more.is_err() || count == 0 {
                break;
            }
            if let (Some(name), Some(id)) = (
                display_name(&item, SIGDN_NORMALDISPLAY),
                display_name(&item, SIGDN_PARENTRELATIVEPARSING),
            ) {
                apps.push(App {
                    name,
                    launch: format!(r"shell:AppsFolder\{id}"),
                });
            }
        }
        Ok(apps)
    }
}

pub fn find_app(name: &str) -> Result<Option<App>> {
    let apps = on_shell_thread(installed_apps)?;
    Ok(best_match(&apps, name).cloned())
}

/// The exact name, else the shortest that starts with or contains it.
fn best_match<'a>(apps: &'a [App], name: &str) -> Option<&'a App> {
    let wanted = name.trim().trim_end_matches(".exe").to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let rank = |app: &App| {
        let name = app.name.to_lowercase();
        if name == wanted {
            Some(0)
        } else if name.starts_with(&wanted) {
            Some(1)
        } else {
            name.contains(&wanted).then_some(2)
        }
    };
    apps.iter()
        .filter_map(|a| rank(a).map(|r| (r, a.name.len(), a)))
        .min_by_key(|(rank, len, _)| (*rank, *len))
        .map(|(_, _, app)| app)
}

/// Opens an address or app with its default handler. No arguments.
pub fn open(target: &str) -> Result<()> {
    let target = HSTRING::from(target);
    on_shell_thread(move || {
        // SAFETY: the string outlives the call; the rest is optional.
        let result = unsafe {
            ShellExecuteW(
                None,
                None,
                &target,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // Documented: values above 32 mean success.
        if result.0 as usize > 32 {
            Ok(())
        } else {
            Err(os_error("ShellExecuteW")(
                windows::core::Error::from_thread(),
            ))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_match_prefers_exact_then_prefix_then_short() {
        let apps: Vec<App> = ["Notepad++", "Notepad", "OneNote", "Sticky Notes"]
            .map(|n| App {
                name: n.into(),
                launch: String::new(),
            })
            .into();
        let find = |q| best_match(&apps, q).map(|a| a.name.as_str());
        assert_eq!(find("notepad"), Some("Notepad"));
        assert_eq!(find("Notepad+"), Some("Notepad++"));
        assert_eq!(find("note"), Some("Notepad"));
        assert_eq!(find("sticky"), Some("Sticky Notes"));
        assert_eq!(find("paint"), None);
        assert_eq!(find(" "), None);
    }

    #[test]
    fn notepad_is_installed() {
        let app = find_app("Notepad").unwrap().unwrap();
        assert!(app.launch.starts_with(r"shell:AppsFolder\"));
    }
}
