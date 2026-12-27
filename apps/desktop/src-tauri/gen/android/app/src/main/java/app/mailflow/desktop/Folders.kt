package app.mailflow.desktop

import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.util.concurrent.LinkedBlockingQueue
import org.json.JSONArray
import org.json.JSONObject

/**
 * Pastas escolhidas pelo usuário (ADR 0030). O Rust chama [call] numa thread
 * própria e recebe {"v": resultado} ou {"e": código}, sem texto do sistema.
 */
object Folders {
  /** Resposta da tela de escolha; "" = fechada sem escolher. */
  private val answers = LinkedBlockingQueue<String>()

  fun answer(uri: Uri?) {
    answers.offer(uri?.toString() ?: "")
  }

  @JvmStatic
  fun call(context: Context, op: String, a: String, b: String): String {
    val out = JSONObject()
    try {
      out.put("v", run(context, op, a, b))
    } catch (e: Exception) {
      out.put("e", code(e))
    }
    return out.toString()
  }

  private fun code(e: Throwable): String = when {
    e is SecurityException -> "denied"
    e is FileNotFoundException -> "missing"
    e is UnsupportedOperationException -> "unsupported"
    // O provedor embrulha o "não encontrado" ao conferir se está na pasta.
    e is IllegalArgumentException && e.message.orEmpty().contains("FileNotFound") -> "missing"
    else -> "io"
  }

  private const val ACCESS = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
  private val COLUMNS = arrayOf(
    Document.COLUMN_DOCUMENT_ID,
    Document.COLUMN_DISPLAY_NAME,
    Document.COLUMN_SIZE,
    Document.COLUMN_MIME_TYPE,
  )

  private fun run(context: Context, op: String, a: String, b: String): Any {
    val resolver = context.contentResolver
    val uri = Uri.parse(a)
    return when (op) {
      "pick" -> pick()
      "keep" -> { resolver.takePersistableUriPermission(tree(uri), ACCESS); true }
      "drop" -> { resolver.releasePersistableUriPermission(tree(uri), ACCESS); true }
      "list" -> {
        val kids = DocumentsContract.buildChildDocumentsUriUsingTree(uri, DocumentsContract.getDocumentId(uri))
        val all = JSONArray()
        (resolver.query(kids, COLUMNS, null, null, null) ?: throw IOException()).use {
          while (it.moveToNext()) all.put(row(it, DocumentsContract.buildDocumentUriUsingTree(uri, it.getString(0))))
        }
        all
      }
      "info" -> info(context, uri)
      "file" -> info(context, DocumentsContract.createDocument(resolver, uri, "application/octet-stream", b) ?: throw IOException())
      "folder" -> info(context, DocumentsContract.createDocument(resolver, uri, Document.MIME_TYPE_DIR, b) ?: throw IOException())
      // Sem endereço novo, o documento continua no mesmo.
      "rename" -> info(context, DocumentsContract.renameDocument(resolver, uri, b) ?: uri)
      "delete" -> if (DocumentsContract.deleteDocument(resolver, uri)) true else throw IOException()
      // O descritor passa a ser do Rust, que o fecha.
      "open" -> (resolver.openFileDescriptor(uri, b) ?: throw IOException()).detachFd()
      "free" -> free(context, a)
      else -> throw UnsupportedOperationException()
    }
  }

  private fun tree(uri: Uri): Uri =
    DocumentsContract.buildTreeDocumentUri(uri.authority, DocumentsContract.getTreeDocumentId(uri))

  private fun row(c: Cursor, uri: Uri): JSONArray = JSONArray()
    .put(uri.toString())
    .put(c.getString(1) ?: "")
    .put(if (c.isNull(2)) 0L else c.getLong(2))
    .put(c.getString(3) == Document.MIME_TYPE_DIR)

  private fun info(context: Context, uri: Uri): JSONArray =
    (context.contentResolver.query(uri, COLUMNS, null, null, null) ?: throw IOException()).use {
      if (!it.moveToFirst()) throw FileNotFoundException()
      row(it, uri)
    }

  /** -1 = não dá para saber. Vazio = a área privada do app. */
  private fun free(context: Context, uri: String): Long {
    if (uri.isEmpty()) return context.cacheDir.usableSpace
    val at = Uri.parse(uri)
    if (at.authority != "com.android.externalstorage.documents") return -1
    val volume = DocumentsContract.getDocumentId(at).substringBefore(':')
    @Suppress("DEPRECATION")
    val dir = if (volume == "primary" || volume == "home") Environment.getExternalStorageDirectory() else File("/storage", volume)
    return dir.usableSpace.takeIf { it > 0 } ?: -1
  }

  private fun pick(): String {
    // Uma escolha abandonada não pode responder por esta.
    answers.clear()
    if (!MainActivity.pickFolder()) throw IOException()
    val uri = answers.take()
    if (uri.isEmpty()) return ""
    val at = Uri.parse(uri)
    return DocumentsContract.buildDocumentUriUsingTree(at, DocumentsContract.getTreeDocumentId(at)).toString()
  }
}
