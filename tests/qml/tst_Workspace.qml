import QtQuick
import QtTest
import "../../apps/desktop" as Product
import "../../apps/desktop/RunRows.js" as Rows

TestCase {
  id: suite
  name: "DesktopWorkspace"
  QtObject {
    id: client
    property int connectionGeneration: 0
    property bool ready: true
    property var delayed: null
    property var attention: []
    property var snapshot
    property var example
    property bool hold: false
    property int approvals: 0
    property int marks: 0
    property int cursor: 0
    property string lastId: ""
    property bool mismatch: false
    function managerList(done) { done(true, 200, snapshot) }
    function listAttention(all, done) { done(true, 200, {items:attention}) }
    function attentionAction(id, action, payload, done) {
      ++marks
      attention = []
      done(true, 200, {ok:true, item:{id:id}})
    }
    function getRun(id, done) {
      const row = Object.assign({}, example, {id:id})
      if (hold) delayed = () => done(true, 200, row)
      else done(true, 200, row)
    }
    function listRunChecks(id, done) { done(true, 200, {checks:[]}) }
    function listRunArtifacts(id, done) { done(true, 200, {artifacts:[]}) }
    function listReviews(id, done) {
      done(true, 200, {reviews:[{id:"rev",run_id:id,tree_hash:"abc"}]})
    }
    function reviewDiff(id, done) { done(true, 200, {tree_hash:mismatch ? "def" : "abc",files:[{path:"readme",patch:"rename file"}]}) }
    function runEvents(id, after, done) {
      cursor = after
      done(true, 200, {events:[{sequence:after + 1,kind:"run.created"}]})
    }
    function requestId(key) { return key + Date.now() }
    function approveRun(id, rev, graph, gen, done) {
      suite.compare(rev, 3)
      suite.compare(graph, "hash")
      suite.compare(gen, 2)
      ++approvals
      done(true, 200, example)
    }
    function recordRunNote(id, text, gen, key, done) {
      if (!lastId) {
        lastId = key
        done(false, 0, null, "Lost response")
      } else {
        suite.compare(key, lastId)
        done(true, 200, {ok:true,run_id:id})
      }
    }
  }
  Product.InboxModel { id: inbox; client: client; active: false }
  Product.RunSnapshot { id: detail; client: client; runId: "a"; detailed: true; active: false }

  function init() {
    client.hold = false
    client.ready = true
    client.mismatch = false
    client.approvals = 0
    client.marks = 0
    client.lastId = ""
    client.snapshot = {active:[{id:"a", goal:"Green icons", workspace:"/Projects/App"},
      {id:"b", goal:"Docs",workspace:"/Projects/Core"}], completed:[{id:"c",goal:"Fix tabs"}]}
    client.attention = [{id:"i",title:"Approval",status:"open",run_id:"a"},
      {id:"s",title:"Read",status:"snoozed",run_id:"b"}]
    client.example = {id:"a", revision:3,generation:2,status:"awaiting_approval",mode:"team",
      tasks:[{id:"t"}],plan:{graph_hash:"hash",tasks:[{id:"t",files:["one"]}]}}
    detail.runId = "a"
    inbox.selectedKey = ""
    inbox.filter = ""
  }
  function cleanup() {
    inbox.active = false
    detail.active = false
  }
  function test_grouping() {
    inbox.active = true
    compare(inbox.count, 1)
    compare(inbox.rows.map(r => r.group), ["Needs me", "Working", "Done", "Snoozed"])
    compare(inbox.current.title, "Green icons")
    compare(Rows.filter(inbox.rows, "FIX", "")[0].id, "c")
    compare(Rows.filter(inbox.rows, "", "/Projects/App").length, 1)
    compare(Rows.sections(client.snapshot, client.attention, true).length, 3)
    compare(Rows.sections({active:[{id:".."}],completed:[]}, [], true), null)
    compare(Rows.sections(client.snapshot, [{id:"a"},{id:"a"}], false), null)
  }
  function test_noSelectionDrift() {
    inbox.active = true
    inbox.mark("other", "resolve")
    compare(client.marks, 0)
    inbox.mark("i", "resolve")
    compare(client.marks, 1)
    compare(inbox.current, null)
    inbox.mark("i", "resolve")
    compare(client.marks, 1)
    compare(inbox.count, 0)
  }
  function test_staleRunAndDisconnect() {
    client.hold = true
    detail.active = true
    tryVerify(() => !!client.delayed)
    client.hold = false
    detail.runId = "b"
    tryVerify(() => detail.run?.id === "b")
    client.delayed()
    compare(detail.run.id, "b")
    compare(detail.review.run_id, "b")
    client.ready = false
    compare(detail.run, null)
    compare(detail.events.length, 0)
  }
  function test_reviewAndCursor() {
    client.mismatch = true
    detail.active = true
    tryVerify(() => !!detail.run)
    compare(detail.diff, null)
    verify(detail.missing.indexOf("diff") >= 0)
    client.mismatch = false
    detail.refresh()
    compare(detail.diff.tree_hash, "abc")
    compare(client.cursor, 1)
    compare(detail.events.length, 2)
  }
  function test_approvalChecksFullScope() {
    detail.active = true
    tryVerify(() => detail.canApprove)
    detail.ask("approve", "Approve plan")
    compare(client.approvals, 0)
    client.example = Object.assign({},client.example, {plan:{graph_hash:"hash",tasks:[{id:"t",files:["two"]}]}})
    detail.confirm()
    compare(client.approvals, 0)
    verify(detail.notice.indexOf("changed") >= 0)
    detail.ask("approve", "Approve plan")
    detail.confirm()
    compare(client.approvals, 1)
    detail.confirm()
    compare(client.approvals, 1)
  }
  function test_noteRetry() {
    detail.active = true
    tryVerify(() => detail.available)
    detail.ask("note", "Record", "text")
    detail.confirm()
    compare(detail.notice, "Lost response")
    verify(!!client.lastId)
    client.ready = false
    client.ready = true
    tryVerify(() => detail.available)
    detail.ask("note", "Record", "text")
    detail.confirm()
    compare(detail.notice, "Note recorded in history only.")
  }
}
