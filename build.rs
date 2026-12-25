fn main() {
    slint_build::compile("ui/launcher.slint").unwrap();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Windows 7 has neither, src/win7.rs stands in for them.
        println!("cargo::rustc-link-arg-bins=/DELAYLOAD:combase.dll");
        println!("cargo::rustc-link-arg-bins=/DELAYLOAD:api-ms-win-core-winrt-error-l1-1-0.dll");
        println!("cargo::rustc-link-arg-bins=delayimp.lib");
        // Explorer and the taskbar take the first icon there
        let out = std::env::var("OUT_DIR").unwrap();
        let (rc, res) = (format!("{out}/icon.rc"), format!("{out}/icon.res"));
        let icon = std::fs::canonicalize("skin/icon.ico").unwrap();
        std::fs::write(&rc, format!("1 ICON \"{}\"\n", icon.display())).unwrap();
        let made = std::process::Command::new("llvm-rc").args(["/FO", &res, &rc]).status();
        assert!(made.unwrap().success());
        println!("cargo::rustc-link-arg-bins={res}");
        println!("cargo::rerun-if-changed=skin/icon.ico");
    }
}
