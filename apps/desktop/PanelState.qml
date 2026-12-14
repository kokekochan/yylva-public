import QtQuick
import qs.Ui as Ui

// One panel per host. Only shared presentation state belongs here. Domain
// controllers own their timers and files, while the daemon owns execution.
Ui.Panel {
  property bool openCodeReady: false

  // The standalone app embeds this same controller/view. In that mode the
  // tray popup stays hidden and the content is reparented into a real window.
  property bool standaloneMode: false
  property bool gitOpen: false
  property bool backendReady: false
  property string backendError: ""
  property bool backendLaunchAttempted: false
  property int backendBootTicks: 0
  property int serviceStartAttempts: 0
  property string currentDeviceId: "local"
  property var backendDevices: []
  property double lastSyncAt: 0
  property string previewImageUri: ""
  property var openTabs: []
  property var tabWidths: ({})

  property string sessionId: ""
  property string pendingUser: ""
  property var pendingImages: []
  property bool busy: false
  property string statusText: ""
  property string activityText: ""
  property string usageText: ""
  property string errorText: ""
  property int pollFailures: 0
  property int requestSerial: 0
  property int serviceGeneration: 0
  property int pollTicks: 0
  property bool refreshInFlight: false
  property bool refreshQueued: false
  property string messageSignature: ""

  property var chatSessions: []
  property var allSessions: []
  property bool showAllChats: false
  property string searchQuery: ""
  property var pinnedSessions: []
  property var fileResults: []
  property string lastFileQuery: ""
  property int fileSearchSerial: 0
  property int fileMentionStart: 0
  property string fileMentionQuery: ""

  property var rawModels: []
  property var providerNames: ({})
  property var recentModels: []
  property var modelVariants: ({})
  property var modelRows: []
  property var allModelRows: []
  property var collapsedProviders: ({})
  property var regionChoices: ({})
  property string currentModelKey: ""
  property var currentModel: null
  property bool modelsLoaded: false
  property var favoriteModels: []
  property var iconMap: ({})
  property int iconRevision: 0
  property string iconSignature: ""

  property var agentList: []
  property var openCodeCommands: []
  property var skillList: []
  property bool catalogsLoaded: false
  property bool agentsLoaded: false
  property bool commandsLoaded: false
  property bool skillsLoaded: false

  property bool agentsOpen: false
  property bool agentsRequested: false
  property bool sidebarVisible: true

  property var promptHistory: []
  property int historyIndex: -1
  property string historyDraft: ""

  property var promptQueue: []
  property bool notifyOnFinish: false
  property bool notificationsEnabled: true

  property var pendingPermission: null
  property var pendingPermissions: []
  property var pendingForms: []
  property bool formBusy: false
  property string currentPreset: "system"

  property var attachments: []
  property var imageAttachments: []
  property var backgroundJobs: []
  property int jobSerial: 0
  property var snippets: []
  property string clipboardMode: "input"
  property bool dictationActive: false
  property string dictationBackend: ""
  property string dictationStartText: ""

  property string lastSession: ""
  property var deviceSessions: ({})
  property var sessionDevices: ({})

  property var changelogEntries: []
  property bool changelogOpen: false
  property string lastChangelogSeen: ""
  property var sessionModels: ({})
  property bool restoreDone: false
  property bool stateLoaded: false

  property bool paletteOpen: false
  property string paletteMode: "all"

  property string pendingDeleteId: ""
  property double pendingDeleteAt: 0
  property bool eventsEnabled: true
  property string lastUserMessageId: ""
  property bool eventConnected: false
  property bool eventLeader: false
  property string lastEventType: ""
  property int eventLineCount: 0
  property string lastEventLine: ""

  property bool orchestratorOpen: false
  property string orchestratorMode: "pair"
  property string orchestratorGoal: ""
  property int orchestratorConcurrency: 2
  property real orchestratorBudget: 0
  property var orchestratorRoles: ({ orchestrator: "", executor: "", verifier: "", workers: [] })
  property var orchestratorModelChoices: []
  property var activeRun: null
  property var runSessions: ({})

  property bool runPollBusy: false
  property int runPollSerial: 0
  property int runPollTicks: 0
  property string lastRunPoll: ""

  readonly property int maxInputChars: 12000

  // Only an explicit System or Custom selection follows the host palette.
  property string accentKey: "color2"
  property real accentShade: 1
  property real accentSaturation: 1
  property real accentAlpha: 1.0
  property string themeMode: "yylva-green"
  property string accentCustom: ""      // rgba()/#hex override, empty = use accentKey
  property real panelOpacity: 1.0       // background opacity of the app window
  property var themePalette: ({})

  property bool daemonConnected: false

  property var githubRepos: []
}
