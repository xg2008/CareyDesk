use std::ptr::null_mut;
use winapi::um::{
    handleapi::CloseHandle,
};
use super::wide;

#[link(name = "shell32")]
unsafe extern "system" {
    fn IsUserAnAdmin() -> i32;
}

// ---------- администратор ----------
pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn properties(path: &str) {
    use winapi::um::{shellapi::{SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, ShellExecuteExW}, winuser::SW_SHOW};
    let (verb, file) = (wide("properties"), wide(path));
    unsafe {
        let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = SEE_MASK_INVOKEIDLIST;
        (i.lpVerb, i.lpFile, i.nShow) = (verb.as_ptr(), file.as_ptr(), SW_SHOW);
        ShellExecuteExW(&mut i);
    }
}

/// Окно «Выполнить» самого проводника здесь не используется: оно живёт в отдельном COM-процессе
/// explorer.exe, который после закрытия диалога висит ещё десятки секунд (своё время жизни COM-сервера).
pub fn run_task(cmd: &str) -> bool {
    use winapi::um::processthreadsapi::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
    let cmd = &expand(cmd.trim());
    if cmd.is_empty() {
        return false;
    }
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let mut line = wide(cmd);
        let ok = CreateProcessW(std::ptr::null(), line.as_mut_ptr(), null_mut(), null_mut(), 0, 0, null_mut(), null_mut(), &mut si, &mut pi) != 0;
        if ok {
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
            return true;
        }
        let open = |file: &str, args: &str| {
            let (op, file, args) = (wide("open"), wide(file), wide(args));
            winapi::um::shellapi::ShellExecuteW(null_mut(), op.as_ptr(), file.as_ptr(), args.as_ptr(), std::ptr::null(), 1) as usize > 32
        };
        // "chrome https://…": only the shell knows where such a program is (App Paths), and it wants its arguments apart
        open(cmd, "") || split_args(cmd).is_some_and(|(file, args)| open(file, args))
    }
}

fn split_args(cmd: &str) -> Option<(&str, &str)> {
    let (file, args) = match cmd.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?,
        None => cmd.split_once(' ')?,
    };
    let args = args.trim();
    (!args.is_empty()).then_some((file, args))
}

/// `%VARIABLES%` put in; unknown ones stay as typed.
fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some((before, after)) = rest.split_once('%') {
        out += before;
        match after.split_once('%').and_then(|(name, tail)| Some((std::env::var(name).ok().filter(|_| !name.is_empty())?, tail))) {
            Some((value, tail)) => { out += &value; rest = tail; }
            None => { out.push('%'); rest = after; }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_line_is_split_into_program_and_arguments() {
        assert_eq!(split_args("msedge https://example.com /x"), Some(("msedge", "https://example.com /x")));
        assert_eq!(split_args(r#""C:\My Apps\a.exe"  -v"#), Some((r"C:\My Apps\a.exe", "-v")));
        assert_eq!(split_args("msedge"), None);
        assert_eq!(split_args(r#""C:\My Apps\a.exe""#), None);
    }

    #[test]
    fn known_variables_are_put_in() {
        let path = std::env::var("PATH").unwrap();
        assert_eq!(expand("a %PATH% b"), format!("a {path} b"));
        assert_eq!(expand("50% %no such one% %%"), "50% %no such one% %%");
    }
}
