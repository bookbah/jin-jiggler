fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/main.slint", config)?;

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for asset in ["assets/jin-jiggler.ico", "assets/app.manifest"] {
            println!("cargo:rerun-if-changed={asset}");
        }
        winresource::WindowsResource::new()
            .set_icon("assets/jin-jiggler.ico")
            .set_manifest_file("assets/app.manifest")
            .set("ProductName", "Jin Jiggler")
            .set("FileDescription", "Jin Jiggler")
            .set("LegalCopyright", "Copyright (c) 2026 bookbah")
            .compile()?;
    }
    Ok(())
}
