package app.mailflow.desktop

import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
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
