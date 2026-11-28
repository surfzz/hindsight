use hindsight_setup::payload::{self, Chunk, Crc, Entry, CHUNK};
use std::path::PathBuf;

fn main() {
    if let Err(e) = run() {
        eprintln!("pack: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        return Err("usage: hindsight-pack <stub.exe> <out.exe> <name=path>...".into());
    }
    let stub = std::fs::read(&args[0]).map_err(|e| format!("{}: {e}", args[0]))?;
    if payload::locate(&stub).is_some() {
        return Err("the stub already carries a payload".into());
    }
    let mut entries = Vec::new();
    let mut stream = Vec::new();
    for pair in &args[2..] {
        let (name, path) = pair.split_once('=').ok_or_else(|| format!("expected name=path: {pair}"))?;
        let name = name.replace('\\', "/");
        if !payload::safe_path(&name) {
            return Err(format!("unsafe name: {name}"));
        }
        let bytes = std::fs::read(PathBuf::from(path)).map_err(|e| format!("{path}: {e}"))?;
        let mut crc = Crc::default();
        crc.update(&bytes);
        entries.push(Entry {
            path: name,
            size: bytes.len() as u64,
            crc: crc.finish(),
        });
        stream.extend_from_slice(&bytes);
    }
    let pieces: Vec<&[u8]> = stream.chunks(CHUNK).collect();
    let packed: Vec<Result<Vec<u8>, String>> = std::thread::scope(|s| {
        let jobs: Vec<_> = pieces.iter().map(|p| s.spawn(move || payload::compress(p))).collect();
        jobs.into_iter()
            .map(|j| j.join().unwrap_or_else(|_| Err("compression failed".into())))
            .collect()
    });
    let mut chunks = Vec::new();
    let mut data = Vec::new();
    for (piece, result) in pieces.iter().zip(packed) {
        let bytes = result?;
        chunks.push(Chunk {
            packed: bytes.len() as u32,
            raw: piece.len() as u32,
        });
        data.extend_from_slice(&bytes);
    }
    let mut out = stub.clone();
    let offset = out.len() as u64;
    out.extend_from_slice(&payload::write_header(&entries, &chunks));
    out.extend_from_slice(&data);
    out.extend_from_slice(&payload::trailer(offset));
    std::fs::write(&args[1], &out).map_err(|e| format!("{}: {e}", args[1]))?;
    let check = payload::read_index(&out[offset as usize..]).ok_or("the written payload does not read back")?;
    let d = payload::Decompressor::new()?;
    let mut at = offset as usize + check.data;
    let mut all = Vec::with_capacity(stream.len());
    for c in &check.chunks {
        all.extend_from_slice(&d.run(&out[at..at + c.packed as usize], c.raw as usize)?);
        at += c.packed as usize;
    }
    if all != stream {
        return Err("the written payload does not unpack to the same files".into());
    }
    println!(
        "{} files, {:.1} MB -> {:.1} MB, {}",
        entries.len(),
        stream.len() as f64 / 1e6,
        out.len() as f64 / 1e6,
        args[1]
    );
    Ok(())
}
