fn main() {
    println!("cargo:rerun-if-changed=ui/app.slint");
    println!("cargo:rerun-if-changed=ui/ponya.svg");
    println!("cargo:rerun-if-changed=ui/landscape.svg");
    slint_build::compile("ui/app.slint").expect("compile Ponya's Slint UI");
}
