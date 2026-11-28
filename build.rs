fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // The resource contains the Explorer icon generated from the shared SVG.
        let icon = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("packaging/windows/fast-workflows.res");
        println!("cargo:rerun-if-changed={}", icon.display());
        println!("cargo:rustc-link-arg-bin=fast-workflows={}", icon.display());
    }

    // One widget style on every platform keeps the custom surfaces and std widgets in step.
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("translations")
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    // The interaction tests locate controls by their Slint accessibility labels.
    let config = if std::env::var("PROFILE").as_deref() == Ok("debug") {
        config.with_debug_info(true)
    } else {
        config
    };
    println!("cargo:rerun-if-changed=translations");
    slint_build::compile_with_config("ui/main.slint", config).expect("compile Fast Workflows UI");
}
