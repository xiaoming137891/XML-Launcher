use crate::{
    commands::profile::Profile,
    models::{JavaInfo, Settings},
};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

fn language_code(base: &str, merged: &serde_json::Value) -> Option<&'static str> {
    // Minecraft changed the language key to lower case in 1.11. Earlier than
    // 1.1 there is no language option. Snapshots can use their release date.
    let mut parts = base.split('.');
    match parts.next().and_then(|v| v.parse::<u32>().ok()) {
        Some(1) => {
            let minor = parts
                .next()?
                .split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<u32>()
                .ok()?;
            match minor {
                0 => None,
                1..=10 => Some("zh_CN"),
                _ => Some("zh_cn"),
            }
        }
        Some(2..) => Some("zh_cn"),
        _ => {
            let date = merged["releaseTime"].as_str()?.get(..10)?;
            if date >= "2016-11-14" {
                Some("zh_cn")
            } else if date >= "2012-01-12" {
                Some("zh_CN")
            } else {
                None
            }
        }
    }
}

pub(super) fn first_language(dir: &Path, base: &str, merged: &serde_json::Value) -> io::Result<()> {
    // Let YOSBR seed the full modpack defaults when it supplies its own options.
    if dir.join("config/yosbr/options.txt").exists() {
        return Ok(());
    }
    let Some(lang) = language_code(base, merged) else {
        return Ok(());
    };
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join("options.txt"))
    {
        Ok(mut file) => writeln!(file, "lang:{lang}"),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

// The launcher targets Windows. Keep this binding local to avoid adding a crate.
#[repr(C)]
#[derive(Default)]
struct MemoryStatus {
    length: u32,
    load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page_file: u64,
    avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

#[link(name = "kernel32")]
extern "system" {
    fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
}

pub(super) fn available_mb() -> Option<u32> {
    let mut status = MemoryStatus {
        length: std::mem::size_of::<MemoryStatus>() as u32,
        ..Default::default()
    };
    // SAFETY: status is a fully initialized, writable MEMORYSTATUSEX for the call.
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0)
        .then_some((status.avail_phys / (1024 * 1024)) as u32)
}

pub(super) fn enabled_mods(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|f| {
            f.path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
                && f.file_type().is_ok_and(|ty| ty.is_file())
        })
        .count()
}

#[derive(serde::Serialize)]
pub struct MemoryEstimate {
    available_mb: u32,
    enabled_mods: usize,
    pub memory_mb: u32,
}

pub(super) fn estimate(available_mb: u32, enabled_mods: usize) -> MemoryEstimate {
    // 3 GiB base + 32 MiB per mod, up to 12 GiB. Leave at least a third
    // available to Windows and native game allocations, subject to the 512 MiB minimum.
    let target = 3072 + (enabled_mods.min(288) as u32 * 32);
    let budget = available_mb / 3 * 2;
    let memory_mb = (target.min(budget) / 256 * 256).max(512);
    MemoryEstimate {
        available_mb,
        enabled_mods,
        memory_mb,
    }
}

// Called on the launch-only copy, after applying the per-version profile.
pub(super) fn resolve(
    settings: &mut Settings,
    profile: &Profile,
    java: &JavaInfo,
    memory: Option<MemoryEstimate>,
    window: Option<(u32, u32)>,
) {
    if settings.auto_memory && profile.memory_mb.is_none() {
        if let Some(estimate) = memory {
            settings.memory_mb = estimate.memory_mb;
        }
        if java.arch == "x86" {
            settings.memory_mb = settings.memory_mb.min(1024);
        }
    }
    if settings.follow_launcher_size && !settings.fullscreen {
        if let Some((width, height)) = window {
            settings.window_width = profile.width.unwrap_or(width.clamp(320, 16384));
            settings.window_height = profile.height.unwrap_or(height.clamp(240, 16384));
        }
    }
    if !profile.jvm_args.is_empty() {
        settings.gc_preset = "custom".into();
    } else if settings.gc_preset == "zgc" && (java.major < 17 || java.arch != "x64") {
        settings.gc_preset = "g1".into();
    }
}

pub(super) fn apply_collector(args: &mut Vec<String>, preset: &str) {
    let collector = match preset {
        "g1" => Some("-XX:+UseG1GC"),
        "zgc" => Some("-XX:+UseZGC"),
        "default" => None,
        _ => return,
    };
    // Keep arguments as tokens. Joining and re-parsing would corrupt quoted paths.
    args.retain(|arg| {
        let opt = arg
            .strip_prefix("-XX:+")
            .or_else(|| arg.strip_prefix("-XX:-"));
        !matches!(
            opt,
            Some(
                "UseG1GC"
                    | "UseZGC"
                    | "UseSerialGC"
                    | "UseParallelGC"
                    | "UseParallelOldGC"
                    | "UseConcMarkSweepGC"
                    | "UseParNewGC"
                    | "UseEpsilonGC"
                    | "UseShenandoahGC"
                    | "ZGenerational"
            )
        )
    });
    if let Some(flag) = collector {
        args.push(flag.into());
    }
}

pub(super) fn quit_after_game(
    visibility: &str,
    code: Option<i32>,
    stopped: bool,
    busy: bool,
) -> bool {
    visibility == "hide_exit" && code == Some(0) && !stopped && !busy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_language_respects_original_options_and_legacy_case() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let options = dir.join("options.txt");
        let json = serde_json::Value::Null;
        fs::create_dir(&dir).unwrap();
        first_language(&dir, "1.0", &json).unwrap();
        assert!(!options.exists());
        first_language(&dir, "1.10.2", &json).unwrap();
        assert_eq!(fs::read_to_string(&options).unwrap(), "lang:zh_CN\n");
        fs::write(&options, "lang:en_us\nfullscreen:true\n").unwrap();
        first_language(&dir, "1.20.1", &json).unwrap();
        assert_eq!(
            fs::read_to_string(&options).unwrap(),
            "lang:en_us\nfullscreen:true\n"
        );
        fs::remove_file(&options).unwrap();
        fs::create_dir_all(dir.join("config/yosbr")).unwrap();
        fs::write(dir.join("config/yosbr/options.txt"), "lang:ja_jp\n").unwrap();
        first_language(&dir, "1.20.1", &json).unwrap();
        assert!(!options.exists());
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(language_code("1.11", &json), Some("zh_cn"));
        assert_eq!(language_code("26.1", &json), Some("zh_cn"));
        assert_eq!(
            language_code(
                "custom",
                &serde_json::json!({"releaseTime":"2020-01-01T00:00:00Z"})
            ),
            Some("zh_cn")
        );
    }

    #[test]
    fn quit_only_after_a_known_clean_exit_while_idle() {
        assert!(quit_after_game("hide_exit", Some(0), false, false));
        assert!(!quit_after_game("hide", Some(0), false, false));
        assert!(!quit_after_game("hide_exit", None, false, false));
        assert!(!quit_after_game("hide_exit", Some(1), false, false));
        assert!(!quit_after_game("hide_exit", Some(0), true, false));
        assert!(!quit_after_game("hide_exit", Some(0), false, true));
    }

    #[test]
    fn java_17_x64_preserves_zgc_and_unavailable_memory_uses_manual_fallback() {
        let java = JavaInfo {
            path: String::new(),
            version: String::new(),
            major: 17,
            arch: "x64".into(),
        };
        let mut settings = Settings {
            auto_memory: true,
            memory_mb: 5120,
            gc_preset: "zgc".into(),
            ..Default::default()
        };
        resolve(&mut settings, &Profile::default(), &java, None, None);
        assert_eq!(settings.memory_mb, 5120);
        assert_eq!(settings.gc_preset, "zgc");
    }

    #[test]
    fn old_settings_keep_manual_behavior() {
        let settings: Settings =
            serde_json::from_str(r#"{"memory_mb":6144,"jvm_args":"-Xss1M"}"#).unwrap();
        assert!(!settings.auto_memory && !settings.follow_launcher_size);
        assert_eq!(settings.gc_preset, "custom");
        assert_eq!(settings.memory_mb, 6144);
        assert_eq!(settings.jvm_args, "-Xss1M");
    }

    #[test]
    fn estimate_reserves_ram_and_scales_with_active_mods() {
        assert_eq!(estimate(0, 100).memory_mb, 512);
        assert_eq!(estimate(3072, 100).memory_mb, 2048);
        assert_eq!(estimate(32768, 0).memory_mb, 3072);
        assert_eq!(estimate(32768, 128).memory_mb, 7168);
        assert_eq!(estimate(32768, usize::MAX).memory_mb, 12288);
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("subdir.jar")).unwrap();
        for file in ["a.jar", "b.JAR", "c.jar.disabled", "other.zip"] {
            fs::write(dir.join(file), []).unwrap();
        }
        let count = enabled_mods(&dir);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn explicit_version_values_win_over_launch_defaults() {
        let mut settings = Settings {
            auto_memory: true,
            follow_launcher_size: true,
            gc_preset: "zgc".into(),
            ..Default::default()
        };
        let mut java = JavaInfo {
            path: String::new(),
            version: String::new(),
            major: 8,
            arch: "x64".into(),
        };
        resolve(
            &mut settings,
            &Profile::default(),
            &java,
            Some(estimate(8192, 0)),
            Some((1010, 655)),
        );
        assert_eq!(
            (
                settings.memory_mb,
                settings.window_width,
                settings.window_height
            ),
            (3072, 1010, 655)
        );
        assert_eq!(settings.gc_preset, "g1");
        java.arch = "x86".into();
        resolve(
            &mut settings,
            &Profile::default(),
            &java,
            Some(estimate(8192, 0)),
            None,
        );
        assert_eq!(settings.memory_mb, 1024);
        let profile = Profile {
            memory_mb: Some(6784),
            width: Some(1280),
            height: Some(720),
            jvm_args: "-XX:+UseSerialGC".into(),
            ..Default::default()
        };
        profile.apply(&mut settings).unwrap();
        resolve(
            &mut settings,
            &profile,
            &java,
            Some(estimate(8192, 0)),
            Some((900, 600)),
        );
        assert_eq!(
            (
                settings.memory_mb,
                settings.window_width,
                settings.window_height
            ),
            (6784, 1280, 720)
        );
        assert_eq!(settings.gc_preset, "custom");
        assert_eq!(settings.jvm_args, profile.jvm_args);
    }

    #[test]
    fn collector_replaces_only_collector_switches() {
        let mut args = vec![
            "-XX:+UseG1GC".into(),
            "-XX:-UseZGC".into(),
            "-Dname=my launcher".into(),
        ];
        let original = args.clone();
        apply_collector(&mut args, "custom");
        assert_eq!(args, original);
        apply_collector(&mut args, "zgc");
        assert_eq!(args, ["-Dname=my launcher", "-XX:+UseZGC"]);
        apply_collector(&mut args, "default");
        assert_eq!(args, ["-Dname=my launcher"]);
    }
}
