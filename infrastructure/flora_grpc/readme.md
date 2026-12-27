# Flora.gRPC — protobuf contracts

C# gRPC host project removed (Phase 5). This tree keeps **`.proto` files only** —
shared wire contracts for Rust modules (e.g. `flora-verification` `build.rs`) and future microservices.

- `verification.proto` — compiled by `flora-verification` (`tonic_build`); served only when
  `Verification:ServeNative=true`, production requires loopback (see `flora_api/host_config.rs`).
- `auth.proto` — legacy C#-era wire contract; unused by Rust (no `build.rs`/server references).
  Do not wire it to a server without caller authz / mTLS; see `documents/known/security.md`
  (`grpc-verification-auth-contracts`).

Do not add `.csproj` / generated C# stubs here.
