fn main() -> Result<(), Box<dyn std::error::Error>> {
    let proto = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../infrastructure/flora_grpc/protos/verification.proto"
    );
    let include = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../infrastructure/flora_grpc/protos"
    );
    tonic_build::configure()
        .build_server(true)
        .build_client(true)
        .compile_protos(&[proto], &[include])?;
    Ok(())
}
