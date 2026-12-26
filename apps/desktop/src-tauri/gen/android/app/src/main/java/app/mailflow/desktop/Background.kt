package app.mailflow.desktop

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/** Funções do núcleo em Rust (src/background.rs). */
object Native {
  init {
    System.loadLibrary("mailflow_desktop_lib")
  }

  /** Processo próprio, app fechado: sincroniza e devolve o aviso; `null` = o app está aberto. */
  @JvmStatic external fun closed(context: Context): String?

  /** Processo do app, já aberto: sincroniza por ele e devolve o aviso. */
  @JvmStatic external fun open(): String

  /** O que chegou até aqui já foi visto. */
  @JvmStatic external fun seen()
}

/** Sincronização periódica com o app fechado (ADR 0027). */
class SyncJob : JobService() {
  private val done = AtomicBoolean(false)
  private var link: ServiceConnection? = null

  override fun onStartJob(params: JobParameters): Boolean {
    thread {
      val text = runCatching { Native.closed(applicationContext) }.getOrDefault("")
      if (text != null) {
        Notices.show(this, text)
        finish(params)
      } else {
        Handler(Looper.getMainLooper()).post { askApp(params) }
      }
    }
    return true
  }

  /** O app está aberto, talvez congelado pelo sistema: a ligação o acorda. */
  private fun askApp(params: JobParameters) {
    val reply = Messenger(Handler(Looper.getMainLooper()) { finish(params); true })
    val connection = object : ServiceConnection {
      override fun onServiceConnected(name: ComponentName, service: IBinder) {
        runCatching { Messenger(service).send(Message.obtain().apply { replyTo = reply }) }
          .onFailure { finish(params) }
      }

      override fun onServiceDisconnected(name: ComponentName) = finish(params)
    }
    link = connection
    if (!bindService(Intent(this, OpenAppService::class.java), connection, Context.BIND_AUTO_CREATE)) finish(params)
  }

  private fun finish(params: JobParameters) {
    if (!done.compareAndSet(false, true)) return
    link?.let { runCatching { unbindService(it) } }
    jobFinished(params, false)
  }

  // Sem rede ou sem tempo: a gravação resiste a ser interrompida, e o que
  // faltou vem na próxima rodada.
  override fun onStopJob(params: JobParameters): Boolean {
    done.set(true)
    link?.let { runCatching { unbindService(it) } }
    Handler(Looper.getMainLooper()).postDelayed({ kotlin.system.exitProcess(0) }, 300)
    return false
  }
}

/** Vive no processo do app e só atende o próprio MailFlow. */
class OpenAppService : Service() {
  private val incoming = Messenger(
    Handler(Looper.getMainLooper()) { m ->
      val reply = m.replyTo
      thread {
        val text = runCatching { Native.open() }.getOrDefault("")
        if (!MainActivity.visible) Notices.show(this, text)
        runCatching { reply?.send(Message.obtain()) }
      }
      true
    },
  )

  override fun onBind(intent: Intent?): IBinder = incoming.binder
}

object Notices {
  private const val CHANNEL = "mensagens"
  private const val JOB = 1
  private const val NOTICE = 1

  /** `text`: a quantidade na primeira linha e um remetente em cada uma das outras. */
  fun show(context: Context, text: String) {
    val lines = text.split('\n').filter { it.isNotBlank() }
    val count = lines.firstOrNull()?.toIntOrNull() ?: return
    if (count <= 0 || !allowed(context)) return
    val manager = NotificationManagerCompat.from(context)
    if (Build.VERSION.SDK_INT >= 26) {
      manager.createNotificationChannel(
        NotificationChannel(CHANNEL, "Mensagens novas", NotificationManager.IMPORTANCE_DEFAULT),
      )
    }
    val open = PendingIntent.getActivity(
      context,
      0,
      Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    val title = if (count == 1) "1 mensagem nova" else "$count mensagens novas"
    val base = {
      NotificationCompat.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.ic_notice)
        .setColor(ContextCompat.getColor(context, R.color.slab))
        .setContentTitle(title)
        .setContentIntent(open)
        .setAutoCancel(true)
        .setCategory(NotificationCompat.CATEGORY_EMAIL)
    }
    // Na tela bloqueada, só a quantidade. O assunto nunca aparece.
    val notice = base()
      .setContentText(lines.drop(1).joinToString(", "))
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setPublicVersion(base().build())
      .build()
    try {
      manager.notify(NOTICE, notice)
    } catch (_: SecurityException) {
      // A permissão saiu entre a conferência e o aviso.
    }
  }

  fun clear(context: Context) = NotificationManagerCompat.from(context).cancel(NOTICE)

  fun allowed(context: Context): Boolean =
    NotificationManagerCompat.from(context).areNotificationsEnabled() &&
      (Build.VERSION.SDK_INT < 33 ||
        ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED)

  private fun jobs(context: Context) = context.getSystemService(Context.JOB_SCHEDULER_SERVICE) as JobScheduler

  /** Chamado pelo Rust. 0 = desligado, 1 = ligado sem permissão de aviso, 2 = ligado. */
  @JvmStatic
  fun state(context: Context): Int =
    if (jobs(context).getPendingJob(JOB) == null) 0 else if (allowed(context)) 2 else 1

  /** Chamado pelo Rust. Quinze minutos é o menor intervalo que o Android aceita. */
  @JvmStatic
  fun set(context: Context, on: Boolean): Boolean {
    if (!on) {
      jobs(context).cancel(JOB)
      clear(context)
      return true
    }
    MainActivity.askForNotices()
    val job = JobInfo.Builder(JOB, ComponentName(context, SyncJob::class.java))
      .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
      .setPeriodic(15 * 60_000L)
      .setPersisted(true)
      .build()
    return jobs(context).schedule(job) == JobScheduler.RESULT_SUCCESS
  }

  /** Chamado pelo Rust, que já conferiu o endereço. */
  @JvmStatic
  fun browse(context: Context, url: String): Boolean = runCatching {
    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
  }.isSuccess
}
