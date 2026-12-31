//! Offline Asset De-Xboxer (`native-vi-baker`):
//! - Phase 3 Route A `NVTEX1` final-form linear-BCn texture store + request-log crawler
//! - 100% bit-exact mip-hash verification oracle + positive-control mutant verifier
//! - Offline `shaders.rpf` SGD5/DXBC/XDAT/FSSM indexer & catalog cross-referencer
//! - Offline `.rpf` piece baker: zlib pieces kept as LZ4
//! - Offline `.ttpf` texture archive checker and `NVTXP001` pack baker

pub mod lz4;
pub mod oracle;
pub mod rpf_bake;
pub mod shader_audit;
pub mod store;
pub mod texture_bake;
pub mod gdeflate;
pub mod pack;
pub mod ttpf_bake;
