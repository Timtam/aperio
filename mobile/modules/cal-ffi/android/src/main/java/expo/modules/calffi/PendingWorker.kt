package expo.modules.calffi

import android.content.Context
import android.util.Log
import androidx.work.Constraints
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequest
import androidx.work.WorkInfo
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import java.util.concurrent.TimeUnit

/**
 * Sends the changes that wait for their provider while Aperio is not open
 * (DESIGN-write-operations.md, E15): a job of its own that Android runs once
 * there is a network, also after a restart of the phone. As long as something
 * goes out by itself, each run plans the next one for when that is due.
 *
 * It needs no JavaScript. What it cannot send because it needs you, the app or
 * its background round says.
 */
internal class PendingWorker(context: Context, params: WorkerParameters) :
  Worker(context, params) {

  override fun doWork(): Result =
    try {
      val host = AperioHost.get(applicationContext)
      val next = host.sendPendingWithin(BUDGET_MS.toUInt())
      // After this one: replacing it would stop the job that still runs. One
      // that was stopped is run again, or was replaced by a newer one.
      if (!isStopped) plan(applicationContext, next, ExistingWorkPolicy.APPEND_OR_REPLACE)
      Result.success()
    } catch (error: Throwable) {
      // The next time the app is left plans it anew.
      Log.w(TAG, "the pending changes could not be sent in the background", error)
      Result.failure()
    }

  companion object {
    private const val TAG = "CalFfi"
    private const val NAME = "aperio.pending-changes"

    /** Android stops a job after ten minutes. */
    private const val BUDGET_MS = 120_000

    /** What is due at once and did not go in a whole run waits at least this. */
    private const val PAUSE_MS = 60_000L

    /**
     * Have what waits sent, of which the first is due in [nextInMs] milliseconds;
     * without one there is nothing to send. [anew] as the app is left: a job
     * planned before gives way. Else only one that comes too late for it does, and
     * one that runs is left alone: it plans the next itself. Asks WorkManager, so
     * not for the main thread.
     */
    fun plan(context: Context, nextInMs: ULong?, anew: Boolean) {
      val gives = anew || isPlannedLater(context, nextInMs)
      plan(context, nextInMs, if (gives) ExistingWorkPolicy.REPLACE else ExistingWorkPolicy.KEEP)
    }

    /** Whether the job that is planned comes after what waits is due. */
    private fun isPlannedLater(context: Context, nextInMs: ULong?): Boolean {
      val due = System.currentTimeMillis() + (nextInMs?.toLong() ?: return false)
      val jobs = WorkManager.getInstance(context).getWorkInfosForUniqueWork(NAME).get()
      return jobs.any { it.state == WorkInfo.State.ENQUEUED && it.nextScheduleTimeMillis > due }
    }

    private fun plan(context: Context, nextInMs: ULong?, policy: ExistingWorkPolicy) {
      val next = nextInMs?.toLong() ?: return
      val again = policy == ExistingWorkPolicy.APPEND_OR_REPLACE
      val request = OneTimeWorkRequest.Builder(PendingWorker::class.java)
        .setConstraints(
          Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build(),
        )
        .setInitialDelay(if (again) maxOf(next, PAUSE_MS) else next, TimeUnit.MILLISECONDS)
        .build()
      WorkManager.getInstance(context).enqueueUniqueWork(NAME, policy, request)
    }
  }
}
