import QtQuick
import qs.Commons as Commons
import "UsageLimits.js" as Limits

QtObject {
  id: root
  required property var panel

  // What a model on this machine is doing, as a meter: its title, how far
  // along (by the download's bytes, or by time against what that took last
  // time), and the download's speed. Failed, the title says why, and the
  // logs say more when there are any. Null for a model running or at rest,
  // but one just asked to start, `starting`, is already loading.
  function localMeter(model, starting) {
    if (!model) return null
    var install = model.install || {}
    var elapsed = Math.max(0, (panel.nowMs - Number(model.since_ms || panel.nowMs)) / 1000)
    var timed = function(title, expected) { return { title: title, value: phaseProgress(elapsed, expected), rate: "" } }
    if (model.unit === "removing") return timed(Commons.I18n.t("localModels.removingMeter"), Number(model.expected_remove_seconds) || 10)
    if ((model.unit === "installing" && install.phase === "failed") || (["active", "activating", "deactivating"].indexOf(model.unit) < 0 && String(model.error || "") !== ""))
      return { title: String(model.error || "") || Commons.I18n.t("localModels.setupFailed"), value: -1, rate: "", failed: true, logs: true }
    // Stopped, and too big for the memory free now.
    if ((model.unit === "inactive" || model.unit === "failed") && model.fits === false)
      return { title: Commons.I18n.t("localModels.notEnoughMemory"), value: -1, rate: "", failed: true }
    if (model.unit === "installing" && install.phase === "dependencies") return timed(Commons.I18n.t("localModels.installingMeter"), 30)
    if (model.unit === "installing") {
      var total = Number(install.total_bytes) || 0
      return { title: "", value: total > 0 ? (Number(install.done_bytes) || 0) / total : 0,
               rate: downloadRate(Number(install.rate_bytes_s) || 0), downloading: true }
    }
    if (model.unit === "activating") return timed(Commons.I18n.t("localModels.loadingMeter"), expectedLoadSeconds(model))
    if (model.unit === "deactivating") return timed(Commons.I18n.t("localModels.stoppingMeter"), expectedStopSeconds(model))
    // Between the press and the engine saying it's loading.
    if (starting && model.unit !== "active") return { title: Commons.I18n.t("localModels.loadingMeter"), value: 0, rate: "" }
    return null
  }

  // A start or stop runs steadily to 90% at the time the last one took, then
  // keeps creeping toward 98%, so one that runs long reads as slow, not stuck.
  function phaseProgress(elapsed, expected) {
    if (!(expected > 0)) return 0
    if (elapsed <= expected) return 0.9 * elapsed / expected
    return 0.9 + 0.08 * (1 - Math.exp(-(elapsed - expected) / expected))
  }

  // How far an update is, as one bar from the press until the model is
  // updated: waiting its turn, its download (the engine's bytes, or time where
  // an engine reports none), then, when it ran, the old one stopping and the
  // new one loading. A model that was stopped is stopped again at the end.
  function updateProgress(model, startedMs, nowMs) {
    var seconds = function(fromMs) { return Math.max(0, (nowMs - (fromMs || nowMs)) / 1000) }
    var share = function(elapsed, expected) { return phaseProgress(elapsed, expected) / 0.98 }
    if (model.updating === true && model.unit === "deactivating")
      return 0.7 + 0.05 * share(seconds(Number(model.since_ms)), expectedStopSeconds(model))
    if (model.updating === true && model.unit === "activating")
      return 0.75 + 0.23 * share(seconds(Number(model.since_ms)), expectedLoadSeconds(model))
    var progress = model.update_progress
    if (!progress) return 0.7 * share(seconds(startedMs), 120)
    if (progress.phase === "downloading" && Number(progress.total_bytes) > 0)
      return 0.05 + 0.65 * Math.min(1, Number(progress.done_bytes) / Number(progress.total_bytes))
    return 0.05 * share(seconds(startedMs), 10)
  }

  // How far a CLI package install is, as one monotonic bar from connecting
  // through downloading, verifying, and extracting/hooks. Creeps gently while
  // waiting for the first event, so the bar never sits empty.
  function cliInstallProgress(stage, done, total, startedMs, nowMs) {
    var fraction = total > 0 ? panel.clamp(done / total, 0, 1) : 0
    if (stage === "downloading") return 0.05 + 0.70 * fraction
    if (stage === "verifying") return 0.75 + 0.07 * fraction
    if (stage === "installing") return 0.82 + 0.16 * fraction
    if (total > 0) return panel.clamp(fraction, 0, 0.98)
    var elapsed = Math.max(0, (nowMs - (startedMs || nowMs)) / 1000)
    return 0.03 + 0.09 * phaseProgress(elapsed, 10) / 0.98
  }

  function cliInstallTitle(stage) {
    if (stage === "downloading") return Commons.I18n.t("agents.downloadingMeter")
    if (stage === "verifying") return Commons.I18n.t("agents.verifyingMeter")
    return Commons.I18n.t("agents.installingMeter")
  }

  // How long a start or stop took last time, or a guess where none has run.
  function expectedLoadSeconds(model) {
    return Number(model && model.expected_load_seconds) || 60
  }

  function expectedStopSeconds(model) {
    return Number(model && model.expected_stop_seconds) || 10
  }

  // The CLI's download while a first sign-in installs it: its speed beside
  // its bar, in the decimal units downloads are counted in.
  function downloadRate(rate) {
    return rate > 0 ? Commons.I18n.t("agents.downloadRate").arg(Commons.I18n.formatNumber(Math.round(rate / 1e6), 0)) : ""
  }

  // Whatever keeps the numbers from being current, said beside the last ones
  // known: they stay on show until a check succeeds again. A failed refresh
  // with numbers kept may leave the status empty and say why only in its help.
  function usageNote(item) {
    if (!item || panel.accounts.needsSignIn(item)) return ""
    var status = String(item.usageStatusText || "")
    var stale = item.limitsStale === true || item.stale === true
    if (status === "" && !(stale && String(item.authHelpText || "") !== "")) return ""
    return helpDisplayText(item.authHelpText) || statusDisplayText(status)
  }

  function resetCreditsText(credits) {
    if (!credits || !(Number(credits.available) > 0)) return ""
    var count = Number(credits.available)
    var expires = new Date(String(credits.nextExpiresAt || "")).getTime()
    if (isFinite(expires) && expires > panel.nowMs) {
      return Commons.I18n.tn("agents.freeResetsExpires", count)
        .arg(Commons.I18n.formatNumber(count)).arg(formatDuration(expires - panel.nowMs))
    }
    return freeResetsText(count)
  }

  function freeResetsText(count) {
    return Commons.I18n.tn("agents.freeResets", count).arg(Commons.I18n.formatNumber(count))
  }

  function planLabel(p) {
    var tier = String(p && p.tierLabel || "")
    if (tier === "Prepaid") return Commons.I18n.t("agents.tierPrepaid")
    return tier === "" ? "" : tier.charAt(0).toUpperCase() + tier.slice(1)
  }

  function displayWindows(provider) { return Limits.windows(provider) }
  function bindingWindow(provider) { return Limits.bindingWindow(provider, panel.nowMs) }

  function formatDuration(ms) {
    if (!(ms > 0)) return Commons.I18n.t("agents.durationNow")
    var minutes = Math.floor(ms / 60000)
    var hours = Math.floor(minutes / 60)
    var days = Math.floor(hours / 24)
    if (days > 0) return Commons.I18n.t("agents.durationDaysHours").arg(Commons.I18n.formatNumber(days)).arg(Commons.I18n.formatNumber(hours % 24))
    if (hours > 0) return Commons.I18n.t("agents.durationHoursMinutes").arg(Commons.I18n.formatNumber(hours)).arg(Commons.I18n.formatNumber(minutes % 60))
    return Commons.I18n.t("agents.durationMinutes").arg(Commons.I18n.formatNumber(Math.max(1, minutes)))
  }

  // Keep the host translations for whole-window labels.
  function windowDisplayTitle(title) {
    if (title === "Session") return Commons.I18n.t("agents.windowSession")
    if (title === "Weekly") return Commons.I18n.t("agents.windowWeekly")
    if (title === "Monthly") return Commons.I18n.t("agents.windowMonthly")
    if (title === "Spend limit") return Commons.I18n.t("agents.windowSpendLimit")
    if (title === "Limit") return Commons.I18n.t("agents.windowLimit")
    return title
  }

  // The collectors write a fixed English status; the ones that reach the
  // screen are shown in the current language.
  function statusDisplayText(status) {
    var value = String(status || "")
    if (value === "Balance unavailable") return Commons.I18n.t("agents.balanceUnavailable")
    if (value === "Out of credits") return Commons.I18n.t("agents.outOfCredits")
    var limits = value.match(/^(.+) limits unavailable$/)
    if (limits) return Commons.I18n.t("agents.providerLimitsUnavailable").arg(limits[1])
    var provider = value.match(/^(.+) unavailable$/)
    if (provider) return Commons.I18n.t("agents.providerUnavailable").arg(provider[1])
    if (value === "Sign-in expired") return Commons.I18n.t("agents.signInExpired")
    if (value === "Waiting for auth") return Commons.I18n.t("agents.waitingForAuth")
    if (value === "Limits paused") return Commons.I18n.t("agents.limitsPaused")
    return value
  }

  // The usage collectors cache their help lines in English, so the fixed
  // ones are translated here; commands stay verbatim as arguments, and raw
  // error text from a provider passes through as it came.
  function helpDisplayText(text) {
    var value = String(text || "")
    switch (value) {
    case "Run `claude auth login` to restore authoritative usage.":
      return Commons.I18n.t("agents.helpRunToRestoreUsage").arg("`claude auth login`")
    case "Run `codex login` to authenticate.":
      return Commons.I18n.t("agents.helpRunToAuthenticate").arg("`codex login`")
    case "Start Grok, or run `grok login`, to sign in.":
      return Commons.I18n.t("agents.helpStartOrRunToSignIn").arg("Grok").arg("`grok login`")
    case "Start Grok to see its limits; signing in again is not needed.":
      return Commons.I18n.t("agents.helpStartToSeeLimits").arg("Grok")
    case "Grok's saved sign-in expired. Start Grok to refresh it.":
      return Commons.I18n.t("agents.helpSignInExpired").arg("Grok")
    case "Set FIREWORKS_API_KEY, run `firectl set-api-key`, or sign in to Fireworks in pi or opencode.":
      return Commons.I18n.t("agents.helpFireworksSignIn").arg("FIREWORKS_API_KEY").arg("`firectl set-api-key`")
    case "codex not found in PATH":
      return Commons.I18n.t("agents.helpNotInPath").arg("codex")
    case "Fireworks usage scan failed":
      return Commons.I18n.t("agents.helpScanFailed").arg("Fireworks")
    }
    return value
  }

  // ---------------------------------------------------------------- balance
  //
  // Prepaid agents report a credit ledger instead of rate-limit windows: the
  // record's balance object carries remaining, funded, and spent amounts.

  // A prepaid account runs low the way a subscription window fills up: the
  // last 10% of the funded credits lights the same alarm.
  function balanceAlarming(b) {
    return !!b && b.funded > 0 && b.remaining / b.funded <= 0.1
  }

  function currencyPrefix(currency) {
    var code = String(currency || "").trim().toUpperCase()
    if (!code) return ""
    if (code === "USD") return "$"
    if (code === "EUR") return "€"
    if (code === "GBP") return "£"
    return code + " "
  }

  function formatMoney(value, currency) {
    var amount = Limits.amount(value)
    if (amount < 0) return ""
    if (amount > 0 && amount < 0.01) return "<" + currencyPrefix(currency) + Commons.I18n.formatNumber(0.01, 2)
    return currencyPrefix(currency) + Commons.I18n.formatNumber(amount, 2)
  }

  function balanceValueText(b) {
    var remaining = formatMoney(b.remaining, b.currency)
    var funded = b.funded > 0 ? " / " + formatMoney(b.funded, b.currency) : ""
    return (b.estimated ? "≈ " : "") + remaining + funded + " left"
  }

  // ------------------------------------------------------------------ spend
  //
  // Pay-as-you-go agents report what the account spent over the last 30
  // days, or this month against the cap when its tier sets one, which fills
  // like a limit window.

  function spendAlarming(s) {
    return !!s && s.cap > 0 && s.amount / s.cap >= 0.9
  }

  function spendValueText(s) {
    if (!s) return ""
    var amount = formatMoney(s.amount, s.currency)
    // Added up from this machine's sessions, so only about what was billed.
    if (s.estimated) amount = Commons.I18n.t("agents.spendEstimated").arg(amount)
    return s.cap > 0 ? Commons.I18n.t("agents.spendOfCap").arg(amount).arg(formatMoney(s.cap, s.currency)) : amount
  }

  // What one of the spend's days cost, for its bar's tooltip, with the tokens
  // it took when the record still has them (the last week's). The days end
  // on the collector's today, the last of the record's recent days.
  function spendDayText(s, recentDays, index) {
    if (!s?.through || !(index >= 0 && index < s.days.length)) return ""
    var cost = formatMoney(s.days[index], s.currency)
    if (!cost) return ""
    // Tokens are counted in local days, so a record dated in UTC days has
    // none to pair with its bars.
    var recent = s.utc ? [] : (recentDays || [])
    var day = new Date(s.through + "T12:00:00")
    if (!isFinite(day.getTime()) || Qt.formatDate(day, "yyyy-MM-dd") !== s.through) return ""
    day.setDate(day.getDate() - (s.days.length - 1 - index))
    var date = Qt.formatDate(day, "yyyy-MM-dd")
    var label = day.toLocaleDateString(Qt.locale(Commons.I18n.formatLocale), "d MMM")
    if (s.estimated) cost = Commons.I18n.t("agents.spendEstimated").arg(cost)
    var tokens = 0
    for (var i = 0; i < recent.length; i++)
      if (recent[i]?.date === date) tokens = Limits.amount(recent[i].totalTokens ?? recent[i].messageCount)
    return tokens > 0
      ? Commons.I18n.tn("agents.spendDayTokens", tokens).arg(label).arg(cost).arg(panel.usage.formatTokenCount(tokens))
      : Commons.I18n.t("agents.spendDay").arg(label).arg(cost)
  }
}
