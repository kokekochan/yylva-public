.pragma library

// Only render the public report. Never fall back to displaying a command's
// raw output, error body or arbitrary object fields.
function line(value) {
  return typeof value === "string" && value.length <= 1024 && value.trim() !== ""
    && !/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/.test(value)
}

function count(value) {
  return Number.isSafeInteger(value) && value >= 0
}

function parse(output) {
  if (typeof output !== "string" || output.length > 32768) return null
  var result
  try { result = JSON.parse(output) } catch (e) { return null }
  if (!result || !line(result.summary) || !result.counts
      || !count(result.counts.runs) || !count(result.counts.snapshots)
      || !Object.keys(result.counts).every(function(key) { return count(result.counts[key]) })
      || !Array.isArray(result.limitations) || result.limitations.length > 12
      || !result.limitations.every(line)
      || !Array.isArray(result.recommendations) || result.recommendations.length > 8) return null
  var rows = []
  for (var item of result.recommendations) {
    if (!item || ["model_fit", "local_command", "quota", "context", "retry"].indexOf(item.kind) < 0
        || !line(item.title) || !line(item.evidence) || !line(item.action)) return null
    rows.push({ kind: item.kind, title: item.title, evidence: item.evidence, action: item.action })
  }
  return { summary: result.summary, recommendations: rows, limitations: result.limitations }
}
