fn main() {
    slint_build::compile("src/main.slint").expect("failed to compile Slint UI");
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .compile()
        .expect("failed to compile Windows icon resource");
}
