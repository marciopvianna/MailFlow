//! O que só existe no Android: pasta do app, verificador de certificados do
//! sistema e arquivos que o diálogo devolve como `content://`.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::FromRawFd;
use std::path::{Path, PathBuf};

use jni::objects::{JClass, JObject, JString};
use jni::{Env, JavaVM, jni_sig, jni_str};
use mailflow_storage::Store;
use mailflow_storage::profile::{self, DataLocation, Inputs};
use tauri::AppHandle;
use tauri_plugin_dialog::FilePath;
use tauri_plugin_fs::{FsExt, OpenOptions};

use crate::compose_cmds::safe_file_name;
use crate::documents::{Doc, Documents};

/// Pasta dos dados, na área privada do app.
pub fn location() -> Option<DataLocation> {
    let files = init()?;
    profile::resolve(&Inputs {
        env: &|k| (k == "XDG_DATA_HOME").then(|| files.clone().into_os_string()),
        exe_dir: None,
    })
    .ok()
}

fn notices<T>(
    f: impl FnOnce(&mut Env<'_>, &JClass<'_>, &JObject<'_>) -> Result<T, jni::errors::Error>,
) -> Option<T> {
    with_class("app.mailflow.desktop.Notices", f)
}

/// Chama um método de uma classe do app. Threads do Rust não as enxergam: o
/// carregador vem do contexto.
fn with_class<T>(
    name: &str,
    f: impl FnOnce(&mut Env<'_>, &JClass<'_>, &JObject<'_>) -> Result<T, jni::errors::Error>,
) -> Option<T> {
    let ctx = ndk_context::android_context();
    // SAFETY: como em `init`.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    vm.attach_current_thread(|env| -> Result<T, jni::errors::Error> {
        // SAFETY: referência global mantida pelo Tauri; não é liberada aqui.
        let context = unsafe { JObject::from_raw(env, ctx.context().cast()) };
        let r = (|| {
            let loader = env
                .call_method(
                    &context,
                    jni_str!("getClassLoader"),
                    jni_sig!("()Ljava/lang/ClassLoader;"),
                    &[],
                )?
                .l()?;
            let name = env.new_string(name)?;
            let class = env
                .call_method(
                    &loader,
                    jni_str!("loadClass"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
                    &[(&name).into()],
                )?
                .l()?;
            let class = env.cast_local::<JClass>(class)?;
            f(env, &class, &context)
        })();
        env.exception_clear();
        r
    })
    .ok()
}

/// 0 = desligado, 1 = ligado sem permissão de aviso, 2 = ligado.
pub fn notices_state() -> Option<i32> {
    notices(|env, class, context| {
        env.call_static_method(
            class,
            jni_str!("state"),
            jni_sig!("(Landroid/content/Context;)I"),
            &[context.into()],
        )?
        .i()
    })
}

pub fn notices_set(on: bool) -> bool {
    notices(|env, class, context| {
        env.call_static_method(
            class,
            jni_str!("set"),
            jni_sig!("(Landroid/content/Context;Z)Z"),
            &[context.into(), on.into()],
        )?
        .z()
    })
    .unwrap_or(false)
}

pub fn browse(url: &str) -> bool {
    notices(|env, class, context| {
        let url = env.new_string(url)?;
        env.call_static_method(
            class,
            jni_str!("browse"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Z"),
            &[context.into(), (&url).into()],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// Uma operação de `Folders` (Folders.kt).
fn folders(op: &str, a: &str, b: &str) -> io::Result<serde_json::Value> {
    let text = with_class("app.mailflow.desktop.Folders", |env, class, context| {
        let (op, a, b) = (env.new_string(op)?, env.new_string(a)?, env.new_string(b)?);
        let out = env
            .call_static_method(
                class,
                jni_str!("call"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
                &[context.into(), (&op).into(), (&a).into(), (&b).into()],
            )?
            .l()?;
        env.cast_local::<JString>(out)?.try_to_string(env)
    })
    .ok_or(io::ErrorKind::Other)?;
    let mut v: serde_json::Value = serde_json::from_str(&text)?;
    if let Some(e) = v.get("e").and_then(|e| e.as_str()) {
        return Err(match e {
            "denied" => io::ErrorKind::PermissionDenied,
            "missing" => io::ErrorKind::NotFound,
            "unsupported" => io::ErrorKind::Unsupported,
            _ => io::ErrorKind::Other,
        }
        .into());
    }
    Ok(v["v"].take())
}

/// Escolha de pasta do Android. `None` = fechada sem escolher.
pub fn pick_tree() -> io::Result<Option<String>> {
    let v = folders("pick", "", "")?;
    Ok(v.as_str().filter(|s| !s.is_empty()).map(str::to_string))
}

/// Guarda ou devolve o acesso a uma pasta para depois de fechar o app.
pub fn keep_tree(uri: &str, on: bool) -> io::Result<()> {
    folders(if on { "keep" } else { "drop" }, uri, "").map(|_| ())
}

fn doc(v: serde_json::Value) -> io::Result<Doc> {
    let (uri, name, size, folder) = serde_json::from_value(v)?;
    // Tamanho desconhecido vem negativo em alguns provedores.
    let size: i64 = size;
    Ok(Doc {
        uri,
        name,
        size: size.max(0) as u64,
        folder,
    })
}

/// Um arquivo escolhido no diálogo.
pub fn picked_doc(file: &FilePath) -> io::Result<Doc> {
    let FilePath::Url(url) = file else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    Ok(Doc {
        uri: url.to_string(),
        name: display_name(file).unwrap_or_else(|| "arquivo".into()),
        size: Saf
            .open(url.as_str(), false)?
            .metadata()
            .map_or(0, |m| m.len()),
        folder: false,
    })
}

/// A pasta escolhida, com o nome dela.
pub fn folder_doc(uri: &str) -> io::Result<Doc> {
    doc(folders("info", uri, "")?)
}

/// Espaço livre na área privada do app.
pub fn private_space() -> Option<u64> {
    Saf.free_space("")
}

/// Provedores de documentos do Android (Storage Access Framework).
pub struct Saf;

impl Documents for Saf {
    fn children(&self, folder: &str) -> io::Result<Vec<Doc>> {
        match folders("list", folder, "")? {
            serde_json::Value::Array(all) => all.into_iter().map(doc).collect(),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    fn create(&self, folder: &str, name: &str, is_folder: bool) -> io::Result<Doc> {
        doc(folders(
            if is_folder { "folder" } else { "file" },
            folder,
            name,
        )?)
    }

    fn open(&self, uri: &str, write: bool) -> io::Result<File> {
        let fd = folders("open", uri, if write { "w" } else { "r" })?
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n >= 0)
            .ok_or(io::ErrorKind::InvalidData)?;
        // SAFETY: `detachFd` entregou este descritor, e só a quem chamou.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    fn rename(&self, uri: &str, name: &str) -> io::Result<Doc> {
        doc(folders("rename", uri, name)?)
    }

    fn delete(&self, uri: &str) -> io::Result<()> {
        folders("delete", uri, "").map(|_| ())
    }

    fn free_space(&self, folder: &str) -> Option<u64> {
        u64::try_from(folders("free", folder, "").ok()?.as_i64()?).ok()
    }
}

/// Texto de um arquivo escolhido no diálogo, até `max` bytes.
pub fn read_text(app: &AppHandle, file: FilePath, max: u64) -> std::io::Result<String> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    let mut text = String::new();
    app.fs()
        .open(file, opts)?
        .take(max)
        .read_to_string(&mut text)?;
    Ok(text)
}

/// Apaga as cópias de anexos que nenhum rascunho cita. Só ao abrir o app: as
/// de uma mensagem ainda sem rascunho salvo não existem nesse momento.
pub fn drop_unused_copies(store: &Store, cache: &Path) {
    // Sem a lista de rascunhos não dá para saber o que está em uso.
    let Ok(used) = store.draft_files() else {
        return;
    };
    let Ok(dirs) = std::fs::read_dir(cache.join("anexos")) else {
        return;
    };
    for d in dirs.flatten() {
        let path = d.path();
        if !used.iter().any(|f| Path::new(f).starts_with(&path)) {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

/// Liga o verificador de certificados e devolve a pasta privada do app.
fn init() -> Option<PathBuf> {
    let ctx = ndk_context::android_context();
    // SAFETY: o Tauri registra a máquina virtual e o contexto do aplicativo
    // antes de chamar `run`, e ambos vivem até o processo acabar.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    vm.attach_current_thread(|env| -> Result<PathBuf, jni::errors::Error> {
        // SAFETY: referência global mantida pelo Tauri; não é liberada aqui.
        let context = unsafe { JObject::from_raw(env, ctx.context().cast()) };
        let dir = env
            .call_method(
                &context,
                jni_str!("getFilesDir"),
                jni_sig!("()Ljava/io/File;"),
                &[],
            )?
            .l()?;
        let path = env
            .call_method(
                &dir,
                jni_str!("getAbsolutePath"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let path = env.cast_local::<JString>(path)?.try_to_string(env)?;
        rustls_platform_verifier::android::init_with_env(env, context)?;
        Ok(PathBuf::from(path))
    })
    .ok()
}

/// Nome do arquivo segundo o provedor de documentos (`_display_name`).
fn display_name(file: &FilePath) -> Option<String> {
    let FilePath::Url(url) = file else {
        return None;
    };
    let ctx = ndk_context::android_context();
    // SAFETY: como em `init`.
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) };
    vm.attach_current_thread(|env| -> Result<String, jni::errors::Error> {
        // SAFETY: referência global mantida pelo Tauri; não é liberada aqui.
        let context = unsafe { JObject::from_raw(env, ctx.context().cast()) };
        let text = env.new_string(url.as_str())?;
        let uri = env
            .call_static_method(
                jni_str!("android/net/Uri"),
                jni_str!("parse"),
                jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[(&text).into()],
            )?
            .l()?;
        let resolver = env
            .call_method(
                &context,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;
        let null = JObject::null();
        let cursor = env
            .call_method(
                &resolver,
                jni_str!("query"),
                jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),
                &[(&uri).into(), (&null).into(), (&null).into(), (&null).into(), (&null).into()],
            )?
            .l()?;
        if cursor.is_null() {
            return Err(jni::errors::Error::NullPtr("cursor"));
        }
        let read = |env: &mut jni::Env<'_>| -> Result<String, jni::errors::Error> {
            let column = env.new_string("_display_name")?;
            let i = env
                .call_method(
                    &cursor,
                    jni_str!("getColumnIndexOrThrow"),
                    jni_sig!("(Ljava/lang/String;)I"),
                    &[(&column).into()],
                )?
                .i()?;
            env.call_method(&cursor, jni_str!("moveToFirst"), jni_sig!("()Z"), &[])?;
            let name = env
                .call_method(
                    &cursor,
                    jni_str!("getString"),
                    jni_sig!("(I)Ljava/lang/String;"),
                    &[i.into()],
                )?
                .l()?;
            env.cast_local::<JString>(name)?.try_to_string(env)
        };
        let name = read(env);
        env.exception_clear();
        let _ = env.call_method(&cursor, jni_str!("close"), jni_sig!("()V"), &[]);
        name
    })
    .ok()
}

/// Copia para a pasta do app o que foi escolhido: o acesso a `content://`
/// acaba quando o app fecha, e o envio pode ficar para depois.
pub fn copy_in(app: &AppHandle, files: Vec<FilePath>, cache: &Path) -> Vec<FilePath> {
    let dir = cache
        .join("anexos")
        .join(uuid::Uuid::new_v4().simple().to_string());
    files
        .into_iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let name = safe_file_name(&display_name(&f).unwrap_or_else(|| "anexo".into()));
            let mut opts = OpenOptions::new();
            opts.read(true);
            let mut src = app.fs().open(f, opts).ok()?;
            let dir = dir.join(i.to_string());
            std::fs::create_dir_all(&dir).ok()?;
            let to = dir.join(name);
            std::io::copy(&mut src, &mut std::fs::File::create(&to).ok()?).ok()?;
            Some(FilePath::Path(to))
        })
        .collect()
}

pub fn write_out(app: &AppHandle, to: FilePath, data: &[u8]) -> std::io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.write(true).truncate(true).create(true);
    let mut f = app.fs().open(to, opts)?;
    f.write_all(data)?;
    f.flush()
}
