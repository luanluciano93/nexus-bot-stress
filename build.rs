use std::io::Result;

fn main() -> Result<()> {
    // Use local protoc binary if available
    let protoc_path = std::path::Path::new("protoc-bin/bin/protoc.exe");
    if protoc_path.exists() {
        std::env::set_var("PROTOC", protoc_path.canonicalize().unwrap());
    }

    prost_build::compile_protos(
        &["src/proto/appearances.proto"],
        &["src/proto/"],
    )?;
    Ok(())
}
