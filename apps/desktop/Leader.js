.pragma library

// One panel instance owns server-wide work (SSE, icon resolution) while other
// monitors keep their own view state and poll only when they are used.
var panels = []
var leader = null

function register(panel) {
  if (panels.indexOf(panel) < 0) panels.push(panel)
  if (!leader) leader = panel
  notify()
}

function unregister(panel) {
  panels = panels.filter(function(item) { return item !== panel })
  if (leader === panel) leader = panels.length > 0 ? panels[0] : null
  notify()
}

function isLeader(panel) {
  return leader === panel
}

function notify() {
  for (var i = 0; i < panels.length; i++) {
    if (panels[i] && panels[i].setEventLeader) panels[i].setEventLeader(panels[i] === leader)
  }
}