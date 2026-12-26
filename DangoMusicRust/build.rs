use std::process::Command;
fn main() {
    println!("cargo:rerun-if-changed=assets/DangoMusic.ico");
    println!("cargo:rerun-if-changed=assets/dango.rc");
    if std::env::var("TARGET").unwrap() == "x86_64-pc-windows-gnu" {
        let obj = format!("{}/dango.o", std::env::var("OUT_DIR").unwrap());
        match Command::new("windres")
            .args(["-i", "assets/dango.rc", "-O", "coff", "-o", &obj])
            .status()
        {
            Ok(status) if status.success() => println!("cargo:rustc-link-arg={obj}"),
            _ => println!("cargo:warning=windres unavailable, skipping Windows file icon"),
        }
    }
}
