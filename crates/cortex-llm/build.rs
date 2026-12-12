//! Builds llama.cpp (ggml CPU + Metal) and the C shim when the `engine` feature is on (spec 22 §4).
//!
//! Two Mac targets (D-102): Apple silicon (`aarch64`) gets the CPU backend tuned for the M1 and
//! later plus Metal; Intel (`x86_64`) gets the CPU backend only, as llama.cpp's own macOS x64
//! release does (`-DGGML_METAL=OFF`), with the instruction sets every Intel Mac that runs macOS 13
//! has (2017 and later: SSE4.2, AVX, AVX2, FMA, F16C, BMI2), named the way llama.cpp's `CMake` does
//! when `GGML_NATIVE` is off.
//!
//! The shipped Mac app is Apple silicon only (owner, D-106): no bundle builds the Intel branch any
//! more. It stays as dead-but-harmless code for a developer's build and costs nothing on arm64.
//! Windows x64 (D-104): the CPU backend only, built with MSVC the way llama.cpp's `CMake` does for
//! MSVC without `GGML_NATIVE` and with AVX2 (`/arch:AVX2`, `GGML_AVX2 GGML_FMA GGML_F16C`, plus
//! `__BMI2__ GGML_BMI2`, `/utf-8`, `/bigobj`, `_CRT_SECURE_NO_WARNINGS`); no Metal, no Accelerate.
//!
//! There is no `CMake` on the build Mac and none is fetched (D-075): this script compiles the same
//! sources llama.cpp's `CMake` files name, with the `cc` crate, and embeds the Metal kernels the way
//! `GGML_METAL_EMBED_LIBRARY` does (each kernel with its shared headers inlined, then `.incbin`).
//! The C/C++ is always compiled optimised and without debug info, whatever the Cargo profile.

#![allow(
    clippy::many_single_char_names,
    clippy::too_many_lines,
    reason = "one build list per library, in the order of llama.cpp's own build files"
)]

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=shim/cx_shim.cpp");
    println!("cargo:rerun-if-env-changed=CORTEX_LLAMA_CPP_DIR");
    if env::var_os("CARGO_FEATURE_ENGINE").is_none() {
        return;
    }
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let root = env::var_os("CORTEX_LLAMA_CPP_DIR")
        .map_or_else(|| manifest.join("vendor").join("llama.cpp"), PathBuf::from);
    assert!(
        root.join("include").join("llama.h").is_file(),
        "llama.cpp source not found at {} — run scripts/fetch_llama_cpp.sh (pinned tag, SHA-256 checked) \
         or set CORTEX_LLAMA_CPP_DIR",
        root.display()
    );
    let out = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    let target = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = match (os.as_str(), Arch::of(&target)) {
        ("macos", a) => a,
        ("windows", Some(Arch::X86)) => Some(Arch::Win),
        _ => None,
    };
    assert!(
        arch.is_some(),
        "the built-in AI is built for aarch64 or x86_64 Macs and x86_64 Windows, not {os} {target}"
    );
    if let Some(arch) = arch {
        build(&root, &out, &manifest, arch);
    }
}

/// The CPU family the helper is built for (`CARGO_CFG_TARGET_ARCH`, so a cross build is right too).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Arch {
    /// Apple silicon: NEON tuned for the M1 and later, plus Metal.
    Arm,
    /// Intel Macs: AVX2 class CPU code, no Metal.
    X86,
    /// Windows x64 with MSVC: AVX2 class CPU code (D-104).
    Win,
}

impl Arch {
    fn of(target_arch: &str) -> Option<Self> {
        match target_arch {
            "aarch64" => Some(Self::Arm),
            "x86_64" => Some(Self::X86),
            _ => None,
        }
    }
    /// The folder under `ggml-cpu/arch/` with this family's kernels.
    const fn dir(self) -> &'static str {
        match self {
            Self::Arm => "arm",
            Self::X86 | Self::Win => "x86",
        }
    }
    const fn metal(self) -> bool {
        matches!(self, Self::Arm)
    }
}

fn list(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == ext))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn base(b: &mut cc::Build, root: &Path, out: &Path, arch: Arch) {
    b.opt_level(3)
        .debug(false)
        .warnings(false)
        .define("NDEBUG", None)
        .define("GGML_USE_CPU", None);
    if arch != Arch::Win {
        b.flag_if_supported("-Wno-deprecated-declarations")
            .flag_if_supported("-Wno-unused-function");
    }
    match arch {
        Arch::Arm => {
            b.flag("-mcpu=apple-m1")
                .define("GGML_USE_METAL", None)
                .define("GGML_METAL_EMBED_LIBRARY", None)
                .define("GGML_METAL_NDEBUG", None);
        }
        Arch::X86 => {
            // ggml-cpu/CMakeLists.txt, x86 without GGML_NATIVE: one flag and one definition each
            for (flag, def) in [
                ("-msse4.2", "GGML_SSE42"),
                ("-mf16c", "GGML_F16C"),
                ("-mfma", "GGML_FMA"),
                ("-mbmi2", "GGML_BMI2"),
                ("-mavx", "GGML_AVX"),
                ("-mavx2", "GGML_AVX2"),
            ] {
                b.flag(flag).define(def, None);
            }
        }
        Arch::Win => {
            // ggml-cpu/CMakeLists.txt, MSVC with GGML_AVX2 and GGML_BMI2, GGML_NATIVE off
            b.flag("/arch:AVX2")
                .flag("/utf-8")
                .flag("/bigobj")
                .define("_CRT_SECURE_NO_WARNINGS", None);
            for def in [
                "GGML_AVX2",
                "GGML_FMA",
                "GGML_F16C",
                "__BMI2__",
                "GGML_BMI2",
            ] {
                b.define(def, None);
            }
        }
    }
    b.define("GGML_SCHED_MAX_COPIES", "4")
        .define("GGML_USE_LLAMAFILE", None)
        .define("GGML_USE_CPU_REPACK", None);
    if arch != Arch::Win {
        b.define("GGML_USE_ACCELERATE", None)
            .define("ACCELERATE_NEW_LAPACK", None)
            .define("ACCELERATE_LAPACK_ILP64", None);
    }
    b.include(root.join("ggml").join("include"))
        .include(root.join("ggml").join("src"))
        .include(root.join("ggml").join("src").join("ggml-cpu"))
        .include(root.join("include"))
        .include(root.join("src"))
        .include(out);
}

fn ggml_defs(b: &mut cc::Build, arch: Arch) {
    if arch != Arch::Win {
        b.define("_XOPEN_SOURCE", "600")
            .define("_DARWIN_C_SOURCE", None);
    }
}

fn metal_embed(root: &Path, out: &Path) -> Vec<PathBuf> {
    let metal = root.join("ggml").join("src").join("ggml-metal");
    let kernels = metal.join("kernels");
    let read = |p: &Path| fs::read_to_string(p).unwrap_or_default();
    let common_h = read(&root.join("ggml").join("src").join("ggml-common.h"));
    let impl_h = read(&metal.join("ggml-metal-impl.h"));
    let k_common = read(&kernels.join("common.h"));
    let k_deq = read(&kernels.join("dequantize.h"));
    let k_q = read(&kernels.join("quantize.h"));
    let k_fa = read(&kernels.join("fa_common.metal"));
    let k_fav = read(&kernels.join("fa_vec_common.metal"));
    // the kernel names the runtime looks for: X(SUFFIX, name) in GGML_METAL_LIBS
    let dev = read(&metal.join("ggml-metal-device.m"));
    let mut names = Vec::new();
    let mut inside = false;
    for line in dev.lines() {
        let t = line.trim();
        if t.starts_with("#define GGML_METAL_LIBS") {
            inside = true;
            continue;
        }
        if inside {
            if let Some(rest) = t.strip_prefix("X(") {
                if let Some((_, name)) = rest.split_once(',') {
                    let name = name.split(')').next().unwrap_or("").trim();
                    if !name.is_empty() {
                        names.push(name.to_string());
                    }
                }
            }
            if !t.ends_with('\\') {
                inside = false;
            }
        }
    }
    assert!(
        !names.is_empty(),
        "GGML_METAL_LIBS not found in ggml-metal-device.m"
    );
    let dir = out.join("metal-embed");
    fs::create_dir_all(&dir).unwrap_or_default();
    let mut asm = Vec::new();
    for name in names {
        let src = read(&kernels.join(format!("{name}.metal")));
        assert!(!src.is_empty(), "missing Metal kernel {name}.metal");
        // step 1: shared headers this source includes, then the source
        let mut text = k_common.clone();
        if src.contains("#include \"dequantize.h\"") {
            text.push_str(&k_deq);
        }
        if src.contains("#include \"quantize.h\"") {
            text.push_str(&k_q);
        }
        if src.contains("#include \"fa_common.metal\"") {
            text.push_str(&k_fa);
        }
        if src.contains("#include \"fa_vec_common.metal\"") {
            text.push_str(&k_fav);
        }
        text.push_str(&src);
        // steps 2–4: drop internal includes and `#pragma once`, inline ggml-common.h and the impl header
        let mut done = String::with_capacity(text.len() + common_h.len() + impl_h.len());
        for line in text.lines() {
            let l = line.trim();
            let internal = [
                "#include \"common.h\"",
                "#include \"dequantize.h\"",
                "#include \"quantize.h\"",
                "#include \"fa_common.metal\"",
                "#include \"fa_vec_common.metal\"",
                "#pragma once",
            ];
            if internal.iter().any(|i| l.starts_with(i)) {
                continue;
            }
            if line.contains("__embed_ggml-common.h__") {
                done.push_str(&common_h);
                done.push('\n');
                continue;
            }
            if l.starts_with("#include \"ggml-metal-impl.h\"") {
                done.push_str(&impl_h);
                done.push('\n');
                continue;
            }
            done.push_str(line);
            done.push('\n');
        }
        let sym = name.replace('-', "_");
        let embed = dir.join(format!("ggml-metal-embed-{name}.metal"));
        fs::write(&embed, done).unwrap_or_default();
        let mut s = String::new();
        let _ = writeln!(s, ".section __DATA,__ggml_metallib");
        let _ = writeln!(s, ".globl _ggml_metallib_{sym}_start");
        let _ = writeln!(s, "_ggml_metallib_{sym}_start:");
        let _ = writeln!(s, ".incbin \"{}\"", embed.display());
        let _ = writeln!(s, ".globl _ggml_metallib_{sym}_end");
        let _ = writeln!(s, "_ggml_metallib_{sym}_end:");
        let a = dir.join(format!("ggml-metal-embed-{name}.s"));
        fs::write(&a, s).unwrap_or_default();
        asm.push(a);
    }
    asm
}

/// The Metal backend asks `@available(macOS …)` for newer GPU features. Built for macOS 13
/// (`MACOSX_DEPLOYMENT_TARGET`), those checks stay in the code and call
/// `__isPlatformVersionAtLeast` of clang's runtime library, which rustc's link line (no default
/// libraries) leaves out: link it from the compiler's own resource folder.
fn link_clang_runtime() {
    let cc = cc::Build::new().get_compiler();
    let dir = std::process::Command::new(cc.path())
        .arg("--print-resource-dir")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            PathBuf::from(String::from_utf8_lossy(&o.stdout).trim())
                .join("lib")
                .join("darwin")
        });
    match dir {
        Some(d) if d.join("libclang_rt.osx.a").is_file() => {
            println!("cargo:rustc-link-search=native={}", d.display());
            println!("cargo:rustc-link-lib=static=clang_rt.osx");
        }
        _ => println!("cargo:warning=clang's runtime library not found; linking may fail"),
    }
}

fn build(root: &Path, out: &Path, manifest: &Path, arch: Arch) {
    let g = root.join("ggml").join("src");
    let cpu = g.join("ggml-cpu");
    let metal = g.join("ggml-metal");
    let src = root.join("src");

    fs::write(
        out.join("ggml-version.h"),
        "#pragma once\n#define GGML_VERSION \"1.2.0\"\n#define GGML_COMMIT \"llama.cpp-v1.1.1\"\n\
         #define GGML_VERSION_MAJOR (1)\n#define GGML_VERSION_MINOR (2)\n#define GGML_VERSION_PATCH (0)\n",
    )
    .unwrap_or_default();
    fs::write(
        out.join("llama-version.h"),
        "#pragma once\n#define LLAMA_VERSION \"1.1.1\"\n#define LLAMA_COMMIT \"v1.1.1\"\n",
    )
    .unwrap_or_default();

    // ggml, C
    let mut c = cc::Build::new();
    base(&mut c, root, out, arch);
    ggml_defs(&mut c, arch);
    c.std("c11");
    for f in ["ggml.c", "ggml-alloc.c", "ggml-quants.c"] {
        c.file(g.join(f));
    }
    c.file(cpu.join("ggml-cpu.c"))
        .file(cpu.join("quants.c"))
        .file(cpu.join("arch").join(arch.dir()).join("quants.c"));
    c.compile("cx_ggml_c");

    // ggml, C++ (base, registry, CPU backend, Metal backend)
    let mut cpp = cc::Build::new();
    base(&mut cpp, root, out, arch);
    ggml_defs(&mut cpp, arch);
    cpp.cpp(true).std("c++17");
    for f in [
        "ggml.cpp",
        "ggml-backend.cpp",
        "ggml-backend-meta.cpp",
        "ggml-opt.cpp",
        "ggml-threading.cpp",
        "gguf.cpp",
        "ggml-backend-reg.cpp",
        "ggml-backend-dl.cpp",
    ] {
        cpp.file(g.join(f));
    }
    for f in [
        "ggml-cpu.cpp",
        "repack.cpp",
        "hbm.cpp",
        "traits.cpp",
        "binary-ops.cpp",
        "unary-ops.cpp",
        "vec.cpp",
        "ops.cpp",
    ] {
        cpp.file(cpu.join(f));
    }
    cpp.file(cpu.join("amx").join("amx.cpp"))
        .file(cpu.join("amx").join("mmq.cpp"))
        .file(cpu.join("tiled").join("tiled.cpp"))
        .file(cpu.join("tiled").join("tiled-kernel.cpp"))
        .file(cpu.join("llamafile").join("sgemm.cpp"))
        .file(cpu.join("arch").join(arch.dir()).join("repack.cpp"));
    if arch.metal() {
        for f in list(&metal, "cpp") {
            cpp.file(f);
        }
    }
    cpp.compile("cx_ggml_cpp");

    // ggml, Objective-C (Metal device and context) and the embedded kernels: Apple silicon only
    if arch.metal() {
        let mut m = cc::Build::new();
        base(&mut m, root, out, arch);
        ggml_defs(&mut m, arch);
        for f in list(&metal, "m") {
            m.file(f);
        }
        for a in metal_embed(root, out) {
            m.file(a);
        }
        m.compile("cx_ggml_metal");
    }

    // llama: core sources one by one, model graphs as unity files of 16 (as CMake does)
    let mut l = cc::Build::new();
    base(&mut l, root, out, arch);
    l.cpp(true).std("c++17");
    let core = [
        "llama.cpp",
        "llama-adapter.cpp",
        "llama-arch.cpp",
        "llama-batch.cpp",
        "llama-chat.cpp",
        "llama-context.cpp",
        "llama-cparams.cpp",
        "llama-grammar.cpp",
        "llama-graph.cpp",
        "llama-hparams.cpp",
        "llama-impl.cpp",
        "llama-io.cpp",
        "llama-kv-cache.cpp",
        "llama-kv-cache-iswa.cpp",
        "llama-kv-cache-dsa.cpp",
        "llama-kv-cache-dsa-iswa.cpp",
        "llama-kv-cache-msa.cpp",
        "llama-kv-cache-dsv4.cpp",
        "llama-memory.cpp",
        "llama-moe-cache.cpp",
        "llama-memory-hybrid.cpp",
        "llama-memory-hybrid-iswa.cpp",
        "llama-memory-hybrid-idx.cpp",
        "llama-memory-recurrent.cpp",
        "llama-mmap.cpp",
        "llama-model-loader.cpp",
        "llama-model-saver.cpp",
        "llama-model.cpp",
        "llama-quant.cpp",
        "llama-sampler.cpp",
        "llama-vocab.cpp",
        "unicode-data.cpp",
        "unicode.cpp",
    ];
    for f in core {
        l.file(src.join(f));
    }
    let models = list(&src.join("models"), "cpp");
    let unity = out.join("unity");
    fs::create_dir_all(&unity).unwrap_or_default();
    for (i, chunk) in models.chunks(16).enumerate() {
        let mut s = String::new();
        for f in chunk {
            let _ = writeln!(s, "#include \"{}\"", f.display());
        }
        let p = unity.join(format!("models_{i}.cpp"));
        fs::write(&p, s).unwrap_or_default();
        l.file(p);
    }
    l.include(src.join("models"));
    l.file(manifest.join("shim").join("cx_shim.cpp"));
    l.compile("cx_llama");

    if arch.metal() {
        link_clang_runtime();
    }
    if arch == Arch::Win {
        // MSVC links its C++ runtime by itself; ggml's Windows code needs only kernel32 and advapi32
        println!("cargo:rustc-link-lib=advapi32");
        return;
    }
    let frameworks: &[&str] = if arch.metal() {
        &["Foundation", "Metal", "MetalKit", "Accelerate"]
    } else {
        &["Foundation", "Accelerate"]
    };
    for fw in frameworks {
        println!("cargo:rustc-link-lib=framework={fw}");
    }
    println!("cargo:rustc-link-lib=c++");
}
