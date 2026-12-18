use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=TAKT_VERSION");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let ico_path = manifest_dir.join("assets").join("icon.ico");
    if !ico_path.exists() {
        panic!("missing Windows icon file: {}", ico_path.display());
    }

    let raw_ver = env::var("TAKT_VERSION")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.3.0".to_string()));
    let ver_str = raw_ver.trim().trim_start_matches('v').to_string();
    let (maj, min, pat, rev) = parse_version_quad(&ver_str);

    let ico_escaped = ico_path.to_string_lossy().replace('\\', "/");
    let rc_content = format!(
        r#"1 ICON "{ico_escaped}"

1 VERSIONINFO
FILEVERSION {maj},{min},{pat},{rev}
PRODUCTVERSION {maj},{min},{pat},{rev}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "RakuStudio\0"
            VALUE "FileDescription", "Takt - Native SSH Terminal\0"
            VALUE "FileVersion", "{maj}.{min}.{pat}.{rev}\0"
            VALUE "InternalName", "takt\0"
            VALUE "LegalCopyright", "Copyright (c) 2026 Rogers\0"
            VALUE "OriginalFilename", "takt.exe\0"
            VALUE "ProductName", "Takt\0"
            VALUE "ProductVersion", "{ver_str}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    let rc_path = out_dir.join("takt.rc");
    fs::write(&rc_path, rc_content).expect("failed to write takt.rc");

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        if let Some(rc_exe) = find_msvc_rc() {
            let res_path = out_dir.join("takt.res");
            let status = Command::new(&rc_exe)
                .arg("/nologo")
                .arg("/fo")
                .arg(&res_path)
                .arg(&rc_path)
                .status()
                .expect("failed to invoke rc.exe");
            assert!(status.success(), "rc.exe exited with status {status}");
            println!("cargo:rustc-link-arg-bin=takt={}", res_path.display());
        } else if let Some(llvm_rc) = find_llvm_rc() {
            let res_path = out_dir.join("takt.res");
            let status = Command::new(&llvm_rc)
                .arg("/FO")
                .arg(&res_path)
                .arg(&rc_path)
                .status()
                .expect("failed to invoke llvm-rc");
            assert!(status.success(), "llvm-rc exited with status {status}");
            println!("cargo:rustc-link-arg-bin=takt={}", res_path.display());
        } else {
            println!("cargo:warning=rc.exe / llvm-rc not found, skipping Windows icon resource");
        }
    } else if target_env == "gnu" {
        let windres = find_windres().expect("failed to locate windres for windows-gnu target");
        let obj_path = out_dir.join("takt_res.o");
        let status = Command::new(&windres)
            .arg("-i")
            .arg(&rc_path)
            .arg("-o")
            .arg(&obj_path)
            .arg("-O")
            .arg("coff")
            .status()
            .expect("failed to invoke windres");
        assert!(status.success(), "windres exited with status {status}");
        println!("cargo:rustc-link-arg-bin=takt={}", obj_path.display());
    }
}

fn parse_version_quad(ver: &str) -> (u16, u16, u16, u16) {
    let base = ver.split('-').next().unwrap_or(ver);
    let mut parts = base.split('.').filter_map(|p| p.parse::<u16>().ok());
    (
        parts.next().unwrap_or(1),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn find_msvc_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits_root = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(kits_root)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("x64").join("rc.exe").exists())
        .collect();
    versions.sort();
    versions.pop().map(|p| p.join("x64").join("rc.exe"))
}

fn find_llvm_rc() -> Option<String> {
    for candidate in ["llvm-rc", "llvm-rc-18", "llvm-rc-17"] {
        if Command::new(candidate).arg("/?").output().is_ok() {
            return Some(candidate.to_string());
        }
    }
    None
}

fn find_windres() -> Option<String> {
    for candidate in ["x86_64-w64-mingw32-windres", "windres"] {
        if Command::new(candidate).arg("--version").output().is_ok() {
            return Some(candidate.to_string());
        }
    }
    None
}
