use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=AutoGG.ico");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-env-changed=RC");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let res = dir.join("app.res");
    let rc = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            let data = Command::new("reg.exe")
                .args([
                    "query",
                    r"HKLM\SOFTWARE\Microsoft\Windows Kits\Installed Roots",
                    "/v",
                    "KitsRoot10",
                    "/reg:32",
                ])
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&data.stdout);
            let path = PathBuf::from(text.split_once("REG_SZ")?.1.trim()).join("bin");
            std::fs::read_dir(path)
                .ok()?
                .flatten()
                .map(|e| e.path().join("x64/rc.exe"))
                .filter(|p| p.is_file())
                .max()
        })
        .unwrap_or_else(|| "rc.exe".into());
    let ok = Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("app.rc")
        .status()
        .expect("Install the Windows SDK or set RC to rc.exe");
    assert!(ok.success());
    println!("cargo:rustc-link-arg-bin=AutoGG={}", res.display());
}
