fn main() {
    println!("cargo:rerun-if-changed=payload/neatsay.exe.br");
    tauri_build::build();
}
