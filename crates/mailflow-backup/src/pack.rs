//! Pacotes: `age(zstd(tar))`, cada entrada chamada `<sha256>.eml`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use age::stream::StreamWriter;
use mailflow_storage::backup::PackRow;
use sha2::{Digest, Sha256};

use crate::destination::Destination;
use crate::error::{BackupError, Res, dest_err, local_err};
use crate::key::BackupKey;

const LEVEL: i32 = 3;
const BLOCK: usize = 64 * 1024;

/// Calcula o SHA-256 do que passa por ele.
pub(crate) struct Hashing<T> {
    inner: T,
    hash: Sha256,
    pub len: u64,
}

impl<T> Hashing<T> {
    pub fn new(inner: T) -> Self {
        Hashing {
            inner,
            hash: Sha256::new(),
            len: 0,
        }
    }

    pub fn finish(self) -> (T, String, u64) {
        (self.inner, crate::hex(&self.hash.finalize()), self.len)
    }
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(b)?;
        self.hash.update(&b[..n]);
        self.len += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(b)?;
        self.hash.update(&b[..n]);
        self.len += n as u64;
        Ok(n)
    }
}

type Sink = Hashing<BufWriter<File>>;
type Layers = zstd::Encoder<'static, StreamWriter<Sink>>;

/// Arquivo `age(zstd(..))` em construção, num temporário local.
pub(crate) struct Sealed {
    out: Layers,
    path: PathBuf,
}

impl Sealed {
    pub fn create(path: PathBuf, key: &BackupKey) -> Res<Self> {
        let make = || -> io::Result<Layers> {
            let f = Hashing::new(BufWriter::with_capacity(BLOCK, File::create(&path)?));
            zstd::Encoder::new(key.encrypt(f)?, LEVEL)
        };
        Ok(Sealed {
            out: make().map_err(local_err)?,
            path,
        })
    }

    /// Fecha as camadas: (caminho, SHA-256 e tamanho do arquivo criptografado).
    pub fn close(self) -> Res<(PathBuf, String, u64)> {
        let end = || -> io::Result<(String, u64)> {
            let mut sink = self.out.finish()?.finish()?;
            sink.flush()?;
            let (_, sha, len) = sink.finish();
            Ok((sha, len))
        };
        let (sha, len) = end().map_err(local_err)?;
        Ok((self.path, sha, len))
    }
}

impl Write for Sealed {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.out.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Pacote sendo montado.
pub(crate) struct PackWriter {
    tar: tar::Builder<Hashing<Sealed>>,
    pub objects: Vec<String>,
    pub bytes: u64,
}

impl PackWriter {
    pub fn create(tmp: PathBuf, key: &BackupKey) -> Res<Self> {
        Ok(PackWriter {
            tar: tar::Builder::new(Hashing::new(Sealed::create(tmp, key)?)),
            objects: Vec::new(),
            bytes: 0,
        })
    }

    /// Acrescenta um `.eml` já conferido; confere de novo enquanto copia.
    pub fn add(&mut self, sha: &str, size: u64, file: File) -> Res<()> {
        let mut h = tar::Header::new_gnu();
        h.set_size(size);
        h.set_mode(0o600);
        h.set_mtime(0);
        h.set_entry_type(tar::EntryType::Regular);
        let mut src = Hashing::new(file.take(size));
        self.tar
            .append_data(&mut h, format!("{sha}.eml"), &mut src)
            .map_err(local_err)?;
        let (_, got, len) = src.finish();
        if got != sha || len != size {
            // Mudou entre a conferência e a cópia: o pacote é descartado.
            return Err(BackupError::Local);
        }
        self.objects.push(sha.to_string());
        self.bytes += size;
        Ok(())
    }

    pub fn close(self) -> Res<(PathBuf, PackRow, Vec<String>)> {
        let (sealed, _, raw_size) = self.tar.into_inner().map_err(local_err)?.finish();
        let (path, name, size) = sealed.close()?;
        Ok((
            path,
            PackRow {
                name,
                size,
                raw_size,
            },
            self.objects,
        ))
    }
}

pub(crate) fn pack_name(sha: &str) -> String {
    format!("packs/{sha}.tar.zst.age")
}

/// Abre as camadas de um arquivo do destino, com teto de expansão.
pub(crate) fn unseal<'a>(
    key: &BackupKey,
    input: impl Read + 'a,
    max: u64,
) -> Res<Box<dyn Read + 'a>> {
    let plain = key.decrypt(input)?;
    let z = zstd::Decoder::new(plain).map_err(|_| BackupError::Damaged)?;
    Ok(Box::new(z.take(max)))
}

/// De onde os pacotes são lidos.
pub(crate) struct Source<'a> {
    pub dest: &'a dyn Destination,
    pub key: &'a BackupKey,
    pub cancel: &'a AtomicBool,
}

impl Source<'_> {
    /// Falha de leitura com o destino fora do ar não é cópia danificada.
    pub fn explain(&self, e: BackupError) -> BackupError {
        explain(self.dest, e)
    }
}

pub(crate) fn explain(dest: &dyn Destination, e: BackupError) -> BackupError {
    if !matches!(e, BackupError::Damaged) {
        return e;
    }
    if let Some(f) = dest.take_read_failure() {
        return dest_err(f);
    }
    match dest.open(crate::run::MARKER) {
        Ok(_) => e,
        Err(f) => dest_err(f),
    }
}

/// Lê um pacote inteiro. `each` recebe cada conteúdo esperado, já com o hash
/// conferido ao fim da leitura dele. Devolve os hashes íntegros.
///
/// Erro = pacote ilegível a partir dali; o que veio antes continua valendo e
/// está em `good`.
pub(crate) fn read_pack(
    from: &Source<'_>,
    name: &str,
    raw_size: u64,
    expected: &HashMap<&str, u64>,
    good: &mut Vec<String>,
    each: &mut dyn FnMut(&str, &mut dyn Read) -> Res<()>,
) -> Res<()> {
    let file = from.dest.open(&pack_name(name)).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            BackupError::Damaged
        } else {
            dest_err(e)
        }
    })?;
    let damaged = |_| BackupError::Damaged;
    let mut tar = tar::Archive::new(unseal(from.key, file, raw_size)?);
    for e in tar.entries().map_err(damaged)? {
        if from.cancel.load(Ordering::Relaxed) {
            return Err(BackupError::Cancelled);
        }
        let mut e = e.map_err(damaged)?;
        // O nome só serve para achar o item esperado; nunca vira caminho.
        let sha = {
            let p = e.path_bytes();
            std::str::from_utf8(&p)
                .ok()
                .and_then(|s| s.strip_suffix(".eml"))
                .map(str::to_string)
        };
        let Some(sha) = sha else { continue };
        let Some(&size) = expected.get(sha.as_str()) else {
            continue;
        };
        if e.header().entry_type() != tar::EntryType::Regular || e.size() != size {
            return Err(BackupError::Damaged);
        }
        let mut src = Hashing::new(&mut e);
        each(&sha, &mut src)?;
        io::copy(&mut src, &mut io::sink()).map_err(damaged)?;
        let (_, got, _) = src.finish();
        if got != sha {
            return Err(BackupError::Damaged);
        }
        good.push(sha);
    }
    Ok(())
}

/// Copia por blocos, distinguindo origem danificada de destino sem espaço.
pub(crate) fn copy_out(src: &mut dyn Read, to: &Path) -> Res<()> {
    let mut out = File::create_new(to).map_err(local_err)?;
    let mut buf = vec![0u8; BLOCK];
    loop {
        let n = src.read(&mut buf).map_err(|_| BackupError::Damaged)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(local_err)?;
    }
    out.sync_all().map_err(local_err)
}
