package app.mailflow.desktop

import android.Manifest
import android.os.Build
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.lang.ref.WeakReference
import kotlin.concurrent.thread

class MainActivity : TauriActivity() {
  companion object {
    @Volatile var visible = false
      private set
    private var current: WeakReference<MainActivity>? = null

    /** Pede a permissão de avisos, que existe a partir do Android 13. */
    fun askForNotices() {
      val activity = current?.get() ?: return
      if (Build.VERSION.SDK_INT >= 33 && !Notices.allowed(activity)) {
        activity.runOnUiThread {
          ActivityCompat.requestPermissions(activity, arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        }
      }
    }

    /** Abre a escolha de pastas do Android; a resposta vai para [Folders]. */
    fun pickFolder(): Boolean {
      val activity = current?.get() ?: return false
      activity.runOnUiThread {
        // Aparelho sem a tela do sistema: é como fechar sem escolher.
        runCatching { activity.folders.launch(null) }.onFailure { Folders.answer(null) }
      }
      return true
    }
  }

  // Registrado ao criar a tela: a resposta chega mesmo que o Android a recrie.
  private val folders = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { Folders.answer(it) }

  override fun onDestroy() {
    super.onDestroy()
    if (isFinishing) Folders.answer(null)
  }

  override fun onStart() {
    super.onStart()
    current = WeakReference(this)
    visible = true
    Notices.clear(this)
  }

  // O que chegou com o app na tela não vira aviso depois.
  override fun onStop() {
    super.onStop()
    visible = false
    thread { runCatching { Native.seen() } }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    // A partir do Android 15 o app desenha atrás das barras do sistema: o
    // recuo mantém a tela fora delas, do recorte da câmera e do teclado.
    val content = findViewById<View>(android.R.id.content)
    content.setBackgroundColor(ContextCompat.getColor(this, R.color.slab))
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or
          WindowInsetsCompat.Type.displayCutout() or
          WindowInsetsCompat.Type.ime(),
      )
      view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }

  // A tela não acessa a internet, como no desktop (ADR 0009): só o que o app
  // entrega pelos protocolos internos. A sincronização é feita fora do WebView.
  override fun onWebViewCreate(webView: WebView) {
    webView.settings.blockNetworkLoads = true
    webView.settings.setGeolocationEnabled(false)
    webView.settings.allowFileAccess = false
    webView.settings.allowContentAccess = false
    // As senhas ficam só no cofre do app: o Android não oferece guardá-las
    // na conta do Google nem em outro gerenciador.
    webView.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
  }
}
