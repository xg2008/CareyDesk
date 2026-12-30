use crate::app::{file, App};
use smooth_core::{config::Config, store};
use std::{fs, path::Path};
use windows::{
    core::*,
    Win32::{
        System::Com::*,
        UI::Shell::{Common::COMDLG_FILTERSPEC, *},
    },
};
pub fn choose(export: bool) -> Option<String> {
    unsafe {
        CoUninitialize();
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let d: IFileDialog = CoCreateInstance(if export { &FileSaveDialog } else { &FileOpenDialog }, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("CareyDesk JSON"), pszSpec: w!("*.json") }]).ok()?;
        d.SetDefaultExtension(w!("json")).ok()?;
        if export {
            d.SetFileName(w!("CareyDesk.json")).ok()?;
        }
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM | if export { FOS_OVERWRITEPROMPT } else { FOS_FILEMUSTEXIST }).ok()?;
        d.Show(None).ok()?;
        d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(smooth_platform::util::take)
    }
}
fn encode(c: &Config) -> std::io::Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(&serde_json::json!({"careydesk":1,"config":c}))?)
}
fn decode(bytes: &[u8]) -> std::result::Result<Config, String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let cfg = &v["config"];
    if v["careydesk"] != 1 || ["bar", "general", "fences", "look", "tools", "feeds"].iter().any(|k| !cfg[*k].is_object()) || !cfg["bar"]["layouts"].is_object() || !cfg["fences"]["zones"].is_array() {
        return Err("缺少完整的 CareyDesk 设置".into());
    }
    let c: Config = serde_json::from_value(cfg.clone()).map_err(|e| e.to_string())?;
    validate(c)
}
pub fn validate(mut c: Config) -> std::result::Result<Config, String> {
    let mut ids = std::collections::HashSet::new();
    if !crate::dock::valid(&c.general.desktop_key)
        || !crate::dock::valid(&c.general.topmost_key)
        || c.fences.default_project_fence_root.as_ref().is_some_and(|p| !p.is_absolute())
        || c.fences.zones.iter().any(|z| {
            !ids.insert(z.id.clone())
                || z.id.is_empty()
                || z.storage_root.as_ref().is_some_and(|p| !p.is_absolute() || p.parent().is_none())
                || z.desktop_link.as_ref().is_some_and(|p| p.extension().is_none_or(|e| e != "lnk") || p.parent() != crate::project::desktop().ok().as_deref())
        })
    {
        return Err("快捷键、项目路径或分区编号无效".into());
    }
    c.repair();
    Ok(c)
}
impl App {
    pub fn replace_profile(&mut self, mut new: Config) -> std::result::Result<std::path::PathBuf, String> {
        new.select_display(self.st.cfg.topology.clone());
        let backup = file(&format!("{}.json", crate::fences::new_zone("backup").id));
        let bytes = encode(&self.st.cfg).map_err(|e| e.to_string())?;
        store::write_atomic(&backup, &bytes).map_err(|e| e.to_string())?;
        if let Some(ids) = &mut new.bar.pins {
            ids.retain(|id| !crate::drawer::dock_locked(&self.st, id));
        }
        new.save(&file("config.toml")).map_err(|e| e.to_string())?;
        self.set(|c| *c = new);
        Ok(backup)
    }
    pub fn profile_file(&mut self, export: bool, path: &str) {
        let result = (|| -> std::result::Result<String, String> {
            let p = Path::new(path);
            if !p.extension().is_some_and(|s| s.eq_ignore_ascii_case("json")) {
                return Err("请选择 JSON 文件".into());
            }
            let bytes = encode(&self.st.cfg).map_err(|e| e.to_string())?;
            if export {
                store::write_atomic(p, &bytes).map_err(|e| e.to_string())?;
                return Ok(path.into());
            }
            if fs::metadata(p).map_err(|e| e.to_string())?.len() > 16 << 20 {
                return Err("配置文件过大".into());
            }
            let new = decode(&fs::read(p).map_err(|e| e.to_string())?)?;
            let backup = self.replace_profile(new)?;
            self.close(false);
            Ok(format!("原设置已备份到 {}", backup.display()))
        })();
        match result {
            Ok(msg) => self.say(if export { "配置已导出" } else { "配置已导入" }, &msg),
            Err(e) => self.say("配置操作失败", &e),
        }
    }
}
#[test]
fn profile_roundtrip_and_validation() {
    let mut c = Config::default();
    c.general.music_player = "music".into();
    c.bar.muted_badge_apps.push("chat".into());
    c.bar.drawer_groups.insert("foo".into(), "AI".into());
    c.fences.default_project_fence_root = Some(std::env::temp_dir());
    c.fences.zones.push(crate::fences::new_zone("demo"));
    c.repair();
    assert_eq!(decode(&encode(&c).unwrap()).unwrap(), c);
    assert!(decode(br#"{"careydesk":1,"config":{}}"#).is_err());
    c.general.topmost_key = "Invalid".into();
    assert!(decode(&encode(&c).unwrap()).is_err());
}
