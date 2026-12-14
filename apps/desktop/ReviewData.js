.pragma library
.import "RunRows.js" as Rows

// Wire checks for the displayed artifact. Only the daemon can create, approve,
// apply or undo a review. Approval and applying the patch are separate actions.
function validId(id) {
  return Rows.validId(id) && !/[/\\ ]/.test(id)
}

function validComment(c, reviewId) {
  return c && validId(c.id) && c.review_id === reviewId
    && typeof c.path === "string" && !!c.path && typeof c.body === "string"
    && Number.isInteger(c.line) && c.line >= 0
}

function validReview(r, reviewId, runId) {
  return r && r.id === reviewId && validId(r.id) && validId(r.run_id) && validId(r.tree_hash)
    && (!runId || r.run_id === runId)
    && ["open", "approved", "changes_requested", "applied", "declined", "superseded"].includes(r.status)
    && Array.isArray(r.comments) && r.comments.every(c => validComment(c, reviewId))
}

function validDiff(diff, tree) {
  if (!diff || diff.tree_hash !== tree || !Array.isArray(diff.files) || !diff.files.length) return false
  var seen = Object.create(null)
  for (var file of diff.files) {
    if (!file || typeof file.path !== "string" || !file.path || seen[file.path]) return false
    if (file.rows !== undefined && (!Array.isArray(file.rows)
        || file.rows.some(r => !r || typeof r.text !== "string"
          || (r.spans !== undefined && !Array.isArray(r.spans))))) return false
    if (!file.is_binary && !file.rows?.length && !(typeof file.patch === "string" && file.patch)) return false
    seen[file.path] = true
  }
  return true
}

function available(status, decision) {
  switch (decision) {
    case "approve": return status === "open" || status === "changes_requested"
    case "request": return status === "open" || status === "approved"
    case "apply": return status === "approved"
    case "undo": return status === "applied"
    case "decline":
    case "comment": return status === "open" || status === "approved" || status === "changes_requested"
    default: return false
  }
}

function statusFor(decision) {
  return { approve: "approved", request: "changes_requested", apply: "applied",
           undo: "approved", decline: "declined" }[decision]
}

function validReceipt(review, decision, target, reply) {
  if (!reply) return false
  if (decision === "comment") {
    return validComment(reply, review.id) && reply.path === target.path
      && reply.line === target.line && reply.body === target.body
  }
  if ((decision === "apply" || decision === "undo") && reply.tree_hash !== review.tree_hash)
    return false
  var updated = decision === "approve" || decision === "request" ? reply : reply.review
  return validReview(updated, review.id, review.run_id) && updated.tree_hash === review.tree_hash
    && updated.status === statusFor(decision)
}

function title(decision) {
  return { approve: "Approve review", request: "Request changes", apply: "Apply review",
           undo: "Undo application", decline: "Decline review" }[decision] || ""
}

function consequence(decision) {
  switch (decision) {
    case "approve": return "Approve this tree. Applying it to the checkout is a separate step."
    case "request": return "Mark this review as needing changes. The checkout stays unchanged."
    case "apply": return "Apply the full reviewed patch to the checkout. The index stays unchanged."
    case "undo": return "Revert the applied patch in the checkout. The review returns to approved."
    case "decline": return "Close this review without applying its patch."
    default: return ""
  }
}
