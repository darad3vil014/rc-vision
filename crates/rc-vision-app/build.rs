use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let assets_dir = manifest_dir.join("..").join("..").join("assets");
    let rc_file = assets_dir.join("rc-vision.rc");
    let ico_file = assets_dir.join("rc-vision.ico");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", rc_file.display());
    println!("cargo:rerun-if-changed={}", ico_file.display());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "msvc" {
        let out_res = out_dir.join("rc-vision.res");
        if let Some(rc_bin) = find_msvc_rc() {
            run_rc(&rc_bin, &assets_dir, &rc_file, &out_res);
            println!(
                "cargo:rustc-link-arg-bin=rc-vision-app={}",
                out_res.display()
            );
            return;
        }
        if let Some(llvm_rc) = find_in_path(&["llvm-rc.exe", "llvm-rc"]) {
            run_llvm_rc(&llvm_rc, &assets_dir, &rc_file, &out_res);
            println!(
                "cargo:rustc-link-arg-bin=rc-vision-app={}",
                out_res.display()
            );
            return;
        }
        handle_missing_tool("rc.exe or llvm-rc");
        return;
    }

    let out_obj = out_dir.join("rc-vision-res.o");
    if let Some(windres) = find_in_path(&[
        "x86_64-w64-mingw32-windres",
        "x86_64-w64-mingw32-windres.exe",
        "windres.exe",
        "windres",
    ]) {
        run_windres(&windres, &assets_dir, &rc_file, &out_obj);
        println!(
            "cargo:rustc-link-arg-bin=rc-vision-app={}",
            out_obj.display()
        );
        return;
    }
    if let Some(llvm_rc) = find_in_path(&["llvm-rc.exe", "llvm-rc"]) {
        let out_res = out_dir.join("rc-vision.res");
        run_llvm_rc(&llvm_rc, &assets_dir, &rc_file, &out_res);
        println!(
            "cargo:rustc-link-arg-bin=rc-vision-app={}",
            out_res.display()
        );
        return;
    }

    handle_missing_tool("windres or llvm-rc");
}

fn handle_missing_tool(tool_names: &str) {
    let msg = format!(
        "No Windows resource compiler ({tool_names}) found; rc-vision-app.exe will be built without embedded icon or version metadata"
    );
    if env::var_os("CI").is_some() {
        panic!("{msg}");
    }
    println!("cargo:warning={msg}");
}

fn find_in_path(candidates: &[&str]) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        for cand in candidates {
            let p = dir.join(cand);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn find_msvc_rc() -> Option<PathBuf> {
    if let Some(found) = find_in_path(&["rc.exe", "rc"]) {
        return Some(found);
    }

    let target_arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };

    if let (Some(sdk_dir), Some(sdk_ver)) = (
        env::var_os("WindowsSdkDir"),
        env::var_os("WindowsSDKVersion"),
    ) {
        let ver_str = sdk_ver.to_string_lossy();
        let ver_clean = ver_str.trim_matches(['\\', '/']);
        let cand = PathBuf::from(sdk_dir)
            .join("bin")
            .join(ver_clean)
            .join(target_arch)
            .join("rc.exe");
        if cand.is_file() {
            return Some(cand);
        }
    }

    for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
        let Some(base) = env::var_os(env_key) else {
            continue;
        };
        let kits_bin = PathBuf::from(base)
            .join("Windows Kits")
            .join("10")
            .join("bin");
        if let Ok(entries) = std::fs::read_dir(&kits_bin) {
            let mut version_dirs: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|entry| entry.path()))
                .filter(|p| {
                    p.is_dir()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|s| s.starts_with("10."))
                })
                .collect();
            version_dirs.sort();
            version_dirs.reverse();
            for vdir in version_dirs {
                let cand = vdir.join(target_arch).join("rc.exe");
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
        let legacy = kits_bin.join(target_arch).join("rc.exe");
        if legacy.is_file() {
            return Some(legacy);
        }
    }

    None
}

fn run_rc(rc_bin: &Path, assets_dir: &Path, rc_file: &Path, out_res: &Path) {
    let status = Command::new(rc_bin)
        .arg("/nologo")
        .arg("/I")
        .arg(assets_dir)
        .arg("/fo")
        .arg(out_res)
        .arg(rc_file)
        .status()
        .unwrap_or_else(|e| panic!("failed to spawn {}: {e}", rc_bin.display()));
    assert!(
        status.success(),
        "{} failed with status {status}",
        rc_bin.display()
    );
}

fn run_llvm_rc(llvm_rc: &Path, assets_dir: &Path, rc_file: &Path, out_res: &Path) {
    let status = Command::new(llvm_rc)
        .arg("/I")
        .arg(assets_dir)
        .arg("/FO")
        .arg(out_res)
        .arg(rc_file)
        .status()
        .unwrap_or_else(|e| panic!("failed to spawn {}: {e}", llvm_rc.display()));
    assert!(
        status.success(),
        "{} failed with status {status}",
        llvm_rc.display()
    );
}

fn run_windres(windres: &Path, assets_dir: &Path, rc_file: &Path, out_obj: &Path) {
    let status = Command::new(windres)
        .arg("-O")
        .arg("coff")
        .arg("-I")
        .arg(assets_dir)
        .arg("-i")
        .arg(rc_file)
        .arg("-o")
        .arg(out_obj)
        .status()
        .unwrap_or_else(|e| panic!("failed to spawn {}: {e}", windres.display()));
    assert!(
        status.success(),
        "{} failed with status {status}",
        windres.display()
    );
}
