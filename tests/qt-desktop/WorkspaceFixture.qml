import QtQuick

// Deterministic data for real Qt controls. This object exposes no transport,
// desktop APIs, credentials, paths to a checkout or connection to a daemon.
QtObject {
  readonly property bool ready: true
  readonly property int protocol: 10
  readonly property int connectionGeneration: 1
  property int writes: 0
  readonly property double now: Date.now()
  readonly property var project: "/projects/atlas"
  readonly property var review: ({
    id:"rev-184", run_id:"run-184", status:"open", title:"Route waiting runs to the inbox",
    tree_hash:"7ac81bf99044", comments:[], updated_at:1
  })
  readonly property var completed: [
    card("run-184", "Route waiting runs to the inbox", "team", "done", 2),
    card("run-182", "Restore the terminal selection", "pair", "done", 19),
    card("run-180", "Compact the session header", "team", "done", 32)
  ]
  readonly property var active: [
    card("run-181", "Retry a disconnected device", "pair", "awaiting_approval", 8, "console"),
    card("run-186", "Keep the cursor on the selected file", "team", "running", 3, "console"),
    card("run-185", "Group messages by session", "team", "verifying", 4),
    card("run-183", "Add a weekly usage export", "plan", "planning", 7, "console")
  ]
  function card(id, goal, mode, status, ago, name) {
    return {id, goal, mode, status, workspace:name ? "/projects/" + name : project,
      updated_at:now - ago * 60000, revision:4, generation:0}
  }
  function managerList(done) { done(true, 200, {active,completed,inbox_count:2}) }
  function listAttention(all, done) {
    done(true, 200, {items:[
      {id:"r",run_id:"run-184",title:"Review ready",status:"open",created_at:now-120000,
       body:"Waiting runs now appear at the top of the inbox. Completed runs stay below active work."},
      {id:"p",run_id:"run-181",title:"Plan approval",status:"open",created_at:now-480000,
       body:"Review the retry policy and confirm which connection errors to handle."}
    ]})
  }
  function getRun(id, done) {
    const card = completed.concat(active).find(c => c.id === id)
    if (!card) { done(false,404,null,"Missing run"); return }
    const tasks = ["Routing", "Inbox panel", "Regression tests"].map((title,i) => ({
      title, id:"T" + (i+1), description:"Verify " + title.toLowerCase(), depends:i ? ["T1"] : [],
      status:card.status === "done" ? "done" : "pending",files:[["inbox.ts","Panel.qml","inbox.test.ts"][i]],
      role:"executor",acceptance:["Review the changed file."]
    }))
    done(true,200,Object.assign({}, card, {tasks, sessions:[], concurrency:3, budget:0,
      plan:{tasks:tasks, graph_hash:"9c91d4",goal:card.goal,notes:"Keep the current project selection."}
    }))
  }
  function listReviews(id,done) { done(true, 200, {reviews:id === review.run_id ? [review] : []}) }
  function getReview(id,done) { done(id === review.id,200,review) }
  function listRunArtifacts(id,done) {
    done(true,200,{artifacts:[{id:"doc",kind:"report",name:"Check results",run_id:id,path:"checks.txt"}]})
  }
  function listRunChecks(id,done) {
    done(true,200,{checks:["cargo test", "qmltestrunner", "cargo fmt --check"].map((command,i) => ({
      command,id:"test-"+i,tree_hash:review.tree_hash,status:"passed",run_id:id,output:"Passed"
    }))})
  }
  function runEvents(id,after,done) {
    const events = [
      ["plan.approved","Three tasks can run in separate worktrees."],
      ["task.started","Routing  /  Inbox panel  /  Regression tests"],
      ["task.completed","Waiting runs get a dedicated section."],
      ["run.synthesized","Combined tree  7ac81bf"],
      ["checks.passed","Formatting, unit tests and Qt checks passed."],
      ["review.created","Five files changed. The patch is ready."]
    ]
    done(true,200,{events:after ? [] : events.map((e,i) => ({
      sequence:i+1,kind:e[0],at: new Date(2026, 11, 12, 3, 58 + i*2).getTime(),data:{message:e[1]}
    }))})
  }
  function reviewDiff(id, done) {
    let a = 18, b = 18
    const code = [
      "@@ -18,13 +18,19 @@",
      " export type Lane = 'waiting' | 'working' | 'done';",
      " ",
      "+export function lane(run: Run): Lane {",
      "+  if (run.needsApproval || run.reviewReady) {",
      "+    return 'waiting';",
      "+  }",
      "+  return run.finished ? 'done' : 'working';",
      "+}",
      "+",
      " export function waiting(runs: Run[]) {",
      "-  return runs.filter(run => !run.finished);",
      "+  return runs.filter(run => lane(run) === 'waiting');",
      " }",
      " ",
      " export function active(runs: Run[]) {",
      "-  return runs.filter(run => run.active);",
      "+  return runs.filter(run => lane(run) === 'working');",
      " }",
      " ",
      " export function done(runs: Run[]) {",
      "-  return runs.filter(run => run.finished);",
      "+  return runs.filter(run => lane(run) === 'done');",
      " }"
    ]
    const rows = code.map(raw => {
      const prefix = raw[0], text = prefix === "@" ? raw : raw.slice(1)
      const kind = ({"+":"addition","-":"deletion","@":"hunk"})[prefix] || "context"
      const spans = []
      const keywords = /\b(export|return|function|type|if)\b|'[a-z]+'/g
      let match
      while ((match = keywords.exec(text)) !== null) {
        spans.push({kind:match[0][0] === "'" ? "string" : "keyword",start:match.index,end:match.index+match[0].length})
      }
      return {text,kind,old_line:prefix === "+" || prefix === "@" ? null : a++,
              new_line:prefix === "-" || prefix === "@" ? null : b++,spans}
    })
    let files = [{path:"src/manager/inbox.ts",status:"M",additions:10,deletions:3,rows}]
    for (const path of ["src/manager/queue.ts","src/ui/Panel.qml","src/ui/RunRow.qml","test/inbox.test.ts"]) {
      files.push({path,status:"M",additions:1,deletions:1,rows:[
        {kind:"deletion",old_line:8,text:"// All runs"},
        {kind:"addition",new_line:8,text:"// Runs waiting for review"}
      ]})
    }
    done(true,200,{tree_hash:review.tree_hash,files})
  }
  function attentionAction() { ++writes }
  function approveRun() { ++writes }
  function setReviewStatus() { ++writes }
}
