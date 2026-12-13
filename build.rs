use std::{env, fs, path::PathBuf};

const SIZES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 128];

fn short(b: &mut Vec<u8>, n: usize) {
    b.extend((n as u16).to_le_bytes());
}
fn long(b: &mut Vec<u8>, n: usize) {
    b.extend((n as u32).to_le_bytes());
}

// RT_ICON contains a bottom-up 32-bit DIB followed by a DWORD-aligned AND mask.
fn icon(n: usize) -> Vec<u8> {
    let mut b = Vec::new();
    for x in [40, n, 2 * n, 0x200001, 0, 4 * n * n, 0, 0, 0, 0] {
        long(&mut b, x);
    }
    let stride = n.div_ceil(32) * 4;
    let mut mask = vec![0u8; stride * n];
    for row in 0..n {
        for x in 0..n {
            let mut color = [0usize; 3];
            let mut samples = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = (x * 4 + sx) as f32 * 4.0 / n as f32 + 2.0 / n as f32;
                    let v = ((n - 1 - row) * 4 + sy) as f32 * 4.0 / n as f32 + 2.0 / n as f32;
                    let dx = ((u - 8.).abs() - 4.).max(0.);
                    let dy = ((v - 8.).abs() - 4.).max(0.);
                    if dx * dx + dy * dy > 16. {
                        continue;
                    }
                    let (a, t) = if v < 8. { (u, v) } else { (16. - u, 16. - v) };
                    let arrow = ((3.0..11.8).contains(&a) && (4.25..6.25).contains(&t))
                        || ((a - 12.0 + (t - 5.25).abs()).abs() < 1.25 && a > 9.0 && t > 2.0);
                    let c = if !arrow {
                        [220, 89, 32]
                    } else if v < 8. {
                        [255, 255, 255]
                    } else {
                        [215, 255, 95]
                    };
                    for k in 0..3 {
                        color[k] += c[k];
                    }
                    samples += 1;
                }
            }
            for c in color {
                b.push((c / samples.max(1)) as u8);
            }
            b.push((samples * 255 / 16) as u8);
            if samples == 0 {
                mask[row * stride + x / 8] |= 128 >> (x % 8);
            }
        }
    }
    b.extend(mask);
    b
}

// Build the Windows resource tree directly so portable GNU builds need no rc.exe.
fn directory(b: &mut Vec<u8>, entries: &[(usize, usize)]) {
    b.extend([0; 14]);
    short(b, entries.len());
    for &(id, offset) in entries {
        long(b, id);
        long(b, offset);
    }
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let (machine, addr32nb) = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => (0x8664, 3),
        "x86" => (0x14c, 7),
        "aarch64" => (0xaa64, 2),
        _ => return,
    };
    let mut blobs = SIZES.map(icon).to_vec();
    let mut group = vec![0, 0, 1, 0];
    short(&mut group, SIZES.len());
    for (i, n) in SIZES.into_iter().enumerate() {
        group.extend([n as u8, n as u8, 0, 0]);
        short(&mut group, 1);
        short(&mut group, 32);
        long(&mut group, blobs[i].len());
        short(&mut group, i + 1);
    }
    blobs.push(group);
    let mut data = Vec::new();
    let sub = 0x80000000;
    let group_dir = 32 + 16 + 8 * SIZES.len();
    let languages = group_dir + 24;
    let descriptors = languages + 24 * blobs.len();
    directory(&mut data, &[(3, sub + 32), (14, sub + group_dir)]);
    directory(
        &mut data,
        &(0..SIZES.len())
            .map(|i| (i + 1, sub + languages + 24 * i))
            .collect::<Vec<_>>(),
    );
    directory(&mut data, &[(1, sub + languages + 24 * SIZES.len())]);
    for i in 0..blobs.len() {
        directory(&mut data, &[(0, descriptors + i * 16)]);
    }
    let mut offset = descriptors + 16 * blobs.len();
    let mut reloc = Vec::new();
    for blob in &blobs {
        long(&mut reloc, data.len());
        long(&mut reloc, 0);
        short(&mut reloc, addr32nb);
        long(&mut data, offset);
        long(&mut data, blob.len());
        data.extend([0; 8]);
        offset += blob.len();
    }
    for blob in &blobs {
        data.extend(blob);
    }
    // COFF object with one read-only section and a section-relative RVA per resource.
    let mut obj = Vec::new();
    short(&mut obj, machine);
    short(&mut obj, 1);
    long(&mut obj, 0);
    long(&mut obj, 60 + data.len() + reloc.len());
    long(&mut obj, 1);
    long(&mut obj, 0);
    let name = b".rsrc\0\0\0";
    obj.extend(name);
    obj.extend([0; 8]);
    long(&mut obj, data.len());
    long(&mut obj, 60);
    long(&mut obj, 60 + data.len());
    long(&mut obj, 0);
    short(&mut obj, blobs.len());
    short(&mut obj, 0);
    long(&mut obj, 0x40300040);
    obj.extend(data);
    obj.extend(reloc);
    obj.extend(name);
    long(&mut obj, 0);
    short(&mut obj, 1);
    short(&mut obj, 0);
    obj.extend([3, 0]);
    long(&mut obj, 4);
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("logo.obj");
    fs::write(&path, obj).unwrap();
    println!("cargo:rustc-link-arg={}", path.display());
}
