use std::path::{Path, PathBuf};
use std::process::Command;

const CXX_SOURCES: &[&str] = &[
    "aes_hash.cpp",
    "allocator.cpp",
    "blake2_generator.cpp",
    "bytecode_machine.cpp",
    "cpu.cpp",
    "dataset.cpp",
    "instruction.cpp",
    "instructions_portable.cpp",
    "jit_compiler_x86.cpp",
    "randomx.cpp",
    "soft_aes.cpp",
    "superscalar.cpp",
    "virtual_machine.cpp",
    "vm_compiled.cpp",
    "vm_compiled_light.cpp",
    "vm_interpreted.cpp",
    "vm_interpreted_light.cpp",
];

const C_SOURCES: &[&str] = &[
    "argon2_core.c",
    "argon2_ref.c",
    "argon2_ssse3.c",
    "argon2_avx2.c",
    "reciprocal.c",
    "blake2/blake2b.c",
];

fn compile(clang: &str, src: &Path, out: &Path, extra: &[&str]) {
    let status = Command::new(clang)
        .args(["--target=x86_64-w64-windows-gnu", "-ffreestanding", "-fno-exceptions", "-fno-rtti", "-fno-stack-protector"])
        .args(["-nostdinc", "-nostdlibinc", "-O2", "-DNDEBUG", "-msse2", "-maes", "-mssse3", "-fno-ident"])
        .args(extra)
        .arg("-c")
        .arg(src)
        .arg("-o")
        .arg(out)
        .status()
        .expect("clang not found, install clang to build randomx-uefi");
    assert!(status.success(), "clang failed on {}", src.display());
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let vendor = manifest.join("vendor/src");
    let shim = manifest.join("shim");
    let clang = std::env::var("CLANG").unwrap_or_else(|_| "clang".into());
    let builtin = String::from_utf8(Command::new(&clang).arg("-print-resource-dir").output().unwrap().stdout)
        .unwrap()
        .trim()
        .to_string();

    let common_inc = [
        format!("-I{}", shim.join("include").display()),
        format!("-I{builtin}/include"),
        format!("-I{}", vendor.display()),
        format!("-I{}", vendor.join("blake2").display()),
    ];
    let inc: Vec<&str> = common_inc.iter().map(String::as_str).collect();
    let prelude = format!("{}", shim.join("prelude.h").display());

    let mut objects = Vec::new();
    for name in CXX_SOURCES {
        let obj = out.join(format!("{}.o", name.replace('/', "_")));
        let mut args = vec!["-x", "c++", "-std=c++17", "-include", prelude.as_str()];
        args.extend_from_slice(&inc);
        compile(&clang, &vendor.join(name), &obj, &args);
        objects.push(obj);
    }
    for name in C_SOURCES {
        let obj = out.join(format!("{}.o", name.replace('/', "_")));
        let mut args = vec!["-x", "c", "-std=c11"];
        args.extend_from_slice(&inc);
        compile(&clang, &vendor.join(name), &obj, &args);
        objects.push(obj);
    }
    for (src, name) in [
        (shim.join("virtual_memory_uefi.c"), "virtual_memory_uefi.o"),
    ] {
        let obj = out.join(name);
        let mut args = vec!["-x", "c", "-std=c11"];
        args.extend_from_slice(&inc);
        compile(&clang, &src, &obj, &args);
        objects.push(obj);
    }
    {
        let obj = out.join("runtime.o");
        let mut args = vec!["-x", "c++", "-std=c++17", "-include", prelude.as_str()];
        args.extend_from_slice(&inc);
        compile(&clang, &shim.join("runtime.cpp"), &obj, &args);
        objects.push(obj);
    }
    {
        let obj = out.join("jit_static.o");
        let mut args = vec!["-x", "assembler-with-cpp"];
        args.extend_from_slice(&inc);
        compile(&clang, &vendor.join("jit_compiler_x86_static.S"), &obj, &args);
        objects.push(obj);
    }

    let lib = out.join("librandomx_native.a");
    let _ = std::fs::remove_file(&lib);
    let ar = std::env::var("LLVM_AR").unwrap_or_else(|_| "llvm-ar".into());
    let mut cmd = Command::new(&ar);
    cmd.arg("crs").arg(&lib);
    for o in &objects {
        cmd.arg(o);
    }
    let status = cmd.status().or_else(|_| {
        let mut c = Command::new("llvm-ar-19");
        c.arg("crs").arg(&lib);
        for o in &objects {
            c.arg(o);
        }
        c.status()
    });
    assert!(status.unwrap().success(), "llvm-ar failed");

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=randomx_native");
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=shim");
}
