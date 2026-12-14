import QtQuick
import QtTest
import "../../apps/agents" as Agents

TestCase {
    id: test
    name: "UsageRefresh"
    property var visibleRecords: []

    QtObject {
        id: service
        property var reads: []
        property var collections: []
        function get(path, done) {
            test.compare(path, "/v1/usage/legacy")
            reads.push(done)
        }
        function refreshUsage(config, done) {
            test.compare(config, null)
            collections.push(done)
        }
    }

    Agents.UsageRefresh {
        id: reports
        client: service
        available: false
        onReceived: function(records) { test.visibleRecords = records }
    }

    function init() {
        reports.available = false
        service.reads = []
        service.collections = []
        visibleRecords = []
        reports.available = true
    }

    function test_cacheSurvivesFailedRefresh() {
        reports.request()
        reports.request()
        compare(service.collections.length, 1)
        compare(service.reads.length, 1)
        service.reads.shift()(true, 200, { records: [{ id: "stored" }] })
        compare(visibleRecords[0].id, "stored")
        verify(reports.busy)
        service.collections.shift()(false, 0, null)
        service.reads.shift()(false, 0, { error: "private details" })
        verify(!reports.busy)
        verify(reports.problem.includes("failed"))
        verify(!reports.problem.includes("private details"))
        compare(visibleRecords[0].id, "stored")
        reports.request()
        service.collections.shift()(true, 200, { errors: [] })
        service.reads.shift()(true, 200, { records: [] })
        compare(visibleRecords.length, 0)
        compare(reports.problem, "")
    }

    function test_refreshWinsOverSlowCache() {
        reports.request()
        const initialRead = service.reads.shift()
        service.collections.shift()(true, 200, { errors: [{ error: "private details" }] })
        service.reads.shift()(true, 200, { records: [{ id: "current", stale: true }] })
        initialRead(true, 200, { records: [{ id: "old" }] })
        compare(visibleRecords[0].id, "current")
        verify(visibleRecords[0].stale)
        verify(reports.problem.includes("sources"))
        verify(!reports.problem.includes("private details"))
    }

    function test_reconnectRejectsOldCallbacks() {
        reports.request()
        const oldRead = service.reads.shift()
        const oldRefresh = service.collections.shift()
        reports.available = false
        verify(!reports.busy)
        reports.available = true
        reports.request()
        oldRead(true, 200, { records: [{ id: "obsolete" }] })
        oldRefresh(true, 200, {})
        compare(service.reads.length, 1)
        compare(visibleRecords.length, 0)
        verify(reports.busy)
        service.reads.shift()(true, 200, { records: [] })
        service.collections.shift()(true, 200, {})
        service.reads.shift()(true, 200, { records: "invalid" })
        verify(reports.problem.length > 0)
        verify(!reports.busy)
    }
}
