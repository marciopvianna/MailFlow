//! O que só existe no Android: pasta do app, verificador de certificados do
//! sistema e arquivos que o diálogo devolve como `content://`.

use std::io::Write;
use std::path::{Path, PathBuf};

use jni::objects::{JObject, JString};
use jni::{JavaVM, jni_sig, jni_str};
use tauri::AppHandle;
use tauri_plugin_dialog::FilePath;
use tauri_plugin_fs::{FsExt, OpenOptions};

use crate::compose_cmds::safe_file_name;

/// Liga o verificador de certificados e devolve a pasta privada do app.
pub fn init() -> Option<PathBuf> {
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
