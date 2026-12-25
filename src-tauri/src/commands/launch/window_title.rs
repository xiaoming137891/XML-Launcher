//! Optional instance caption. The process waiter owns the game's handle for the whole call.
use crate::error::{AppError, AppResult};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible, SendMessageTimeoutW, GW_OWNER, SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT,
    WM_SETTEXT,
};

pub(super) fn render(template: &str, name: &str, base: &str, player: &str) -> AppResult<Vec<u16>> {
    // Never use the JVM substitution table here. It also contains the login token.
    let tokens = regex::Regex::new(r"\{(name|version|user)\}").unwrap();
    let caption = tokens.replace_all(template.trim(), |m: &regex::Captures<'_>| {
        match &m[1] {
            "name" => name,
            "version" => base,
            _ => player,
        }
        .to_owned()
    });
    if caption.trim().is_empty()
        || caption.chars().any(char::is_control)
        || caption.encode_utf16().count() > 512
    {
        return Err(AppError::param(
            "替换后的游戏窗口标题无效，请缩短标题或清空后重试",
        ));
    }
    Ok(super::wide(&caption))
}

struct Search {
    pid: u32,
    window: HWND,
}

unsafe fn belongs_to(hwnd: HWND, pid: u32) -> bool {
    let mut owner = 0;
    GetWindowThreadProcessId(hwnd, &mut owner) != 0 && owner == pid && pid != 0
}

fn game_window(class: &str, title: &str) -> bool {
    matches!(class, "GLFW30" | "LWJGL" | "SDL_app" | "SunAwtFrame")
        && title.starts_with("Minecraft")
        && !title.ends_with("Hidden Utility Window")
}

unsafe extern "system" fn inspect(hwnd: HWND, data: LPARAM) -> BOOL {
    // EnumWindows calls synchronously on the enumerating thread.
    let search = &mut *(data as *mut Search);
    if !belongs_to(hwnd, search.pid)
        || IsWindowVisible(hwnd) == 0
        || !GetWindow(hwnd, GW_OWNER).is_null()
    {
        return 1;
    }
    let mut class = [0; 64];
    let mut text = [0; 514];
    let nc = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) as usize;
    let nt = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) as usize;
    if game_window(
        &String::from_utf16_lossy(&class[..nc]),
        &String::from_utf16_lossy(&text[..nt]),
    ) {
        // Refuse to guess if more than one game window matches.
        if !search.window.is_null() {
            return 0;
        }
        search.window = hwnd;
    }
    1
}

pub(super) fn apply(pid: u32, title: &[u16]) {
    if title.last() != Some(&0) || pid == std::process::id() {
        return;
    }
    let mut search = Search {
        pid,
        window: null_mut(),
    };
    // The HWND is never cached between polls. Recheck ownership immediately before sending.
    unsafe {
        if EnumWindows(Some(inspect), &mut search as *mut Search as LPARAM) == 0
            || search.window.is_null()
        {
            return;
        }
        let mut current = [0; 514];
        let len = GetWindowTextW(search.window, current.as_mut_ptr(), current.len() as i32);
        if len <= 0 || &current[..=len as usize] == title || !belongs_to(search.window, pid) {
            return;
        }
        // WM_SETTEXT is marshalled by Windows. Never block shutdown on a hung game.
        SendMessageTimeoutW(
            search.window,
            WM_SETTEXT,
            0,
            title.as_ptr() as LPARAM,
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            100,
            null_mut(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_uses_only_display_values_in_a_single_pass() {
        let rendered = render(
            "  🎮 {name} {version} {user} {auth_access_token}  ",
            "{user}",
            "1.20.1",
            "Steve",
        )
        .unwrap();
        assert_eq!(
            rendered,
            super::super::wide("🎮 {user} 1.20.1 Steve {auth_access_token}")
        );
        assert!(render("{name}", "foo\0bar", "1.20", "Alex").is_err());
        assert!(render("{name}", &"a".repeat(513), "1.20", "Alex").is_err());
    }

    #[test]
    fn ignores_other_classes_utility_windows_and_custom_mod_titles() {
        assert!(game_window("GLFW30", "Minecraft* 1.20.1"));
        assert!(game_window("LWJGL", "Minecraft 1.12"));
        assert!(!game_window("Chrome_WidgetWin_1", "Minecraft 1.20"));
        assert!(!game_window("GLFW30", "Minecraft Hidden Utility Window"));
        assert!(!game_window("GLFW30", "PopupMessageWindow"));
        assert!(!game_window("SDL_app", "Mod settings"));
    }
}
