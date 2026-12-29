package social.flora.mobile.feature.messages

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.ffi.FloraSessionState
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.i18n.format
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.mobile.feature.common.loadConcurrently
import social.flora.mobile.feature.profile.ProfileApi
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.mobile.media.FloraImageStore
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.preload.fetchOrLoad
import social.flora.mobile.preload.loadFloraViewerUuid
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraConfirmDialog
import social.flora.ui.FloraListScrollActivity
import social.flora.ui.FloraPullToRefresh
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTab
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraTabPager
import social.flora.ui.rememberFloraTabPagerState

/**
 * RN `(tabs)/messages/index.tsx` replica: messages hub with the top bar
 * (menu, title, search, create), sort picker, chat folders, conversation list,
 * search overlay, selection chrome/menu and the create-folder / create-group /
 * FSCP unlock sheets. Fixture mode stays fully local; the real path talks to
 * [MessagesApi] only for list/overlay/mutations available in P4-1.
 */
@Composable
fun MessagesScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val menu = LocalFloraShellMenu.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = MessagesFixture.isFixtureMode(fixture)
    val imageStore = if (fixtureMode) null else runtime.imageStore
    val sessionState by runtime.sessionStore.state.collectAsStateWithLifecycle()
    val sessionAuthenticated = sessionState is FloraSessionState.Authenticated
    val api = remember(runtime) { MessagesApi(runtime.apiClient) }
    val profileApi = remember(runtime) { ProfileApi(runtime.apiClient) }
    val dataCache = if (fixture == FloraShellFixture.None) LocalFloraDataCache.current else null
    val scope = rememberCoroutineScope()
    val controller = rememberFscpController(runtime, fixture, fixtureMode, scope)
    val fscpState by controller.state.collectAsStateWithLifecycle()
    val fscpReadiness = fscpReadinessKey(fscpState)
    val fscpChecking = fscpState.initialCheck == FscpInitialCheck.CHECKING
    val focusManager = LocalFocusManager.current
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val listPaddingBottom = sPx(59).dp + maxOf(navBottom, sPx(8).dp) + sPx(15).dp

    var search by remember(fixture) { mutableStateOf(MessagesFixture.initialSearch(fixture)) }
    var searchActive by remember(fixture) {
        mutableStateOf(MessagesFixture.initialSearchActive(fixture))
    }
    var focusToken by remember { mutableIntStateOf(0) }
    var searchTagIndex by remember { mutableIntStateOf(0) }
    var sortOpen by remember { mutableStateOf(false) }
    var sortBy by remember { mutableStateOf(MessagesSort.RECENT) }
    var folderState by remember { mutableStateOf(MESSAGES_ALL_FOLDER) }
    var conversations by remember(fixture, dataCache) {
        mutableStateOf(
            if (fixtureMode) {
                MessagesFixture.conversations(fixture)
            } else {
                dataCache?.peek<MessagesConversationsPage>(
                    FloraPreloadKeys.MESSAGES_CONVERSATIONS,
                )?.items.orEmpty()
            },
        )
    }
    var groups by remember(fixture, dataCache) {
        mutableStateOf(
            if (fixtureMode) {
                MessagesFixture.groups(fixture)
            } else {
                dataCache?.peek<List<MessagesGroup>>(FloraPreloadKeys.MESSAGES_GROUPS).orEmpty()
            },
        )
    }
    var overlay by remember(fixture, dataCache) {
        mutableStateOf(
            if (fixtureMode) {
                MessagesFixture.overlay(fixture)
            } else {
                dataCache?.peek<MessagesOverlay>(FloraPreloadKeys.MESSAGES_OVERLAY)
                    ?: MessagesOverlay()
            },
        )
    }
    var loading by remember(fixture, dataCache) {
        mutableStateOf(
            if (fixtureMode) {
                MessagesFixture.initialLoading(fixture)
            } else {
                dataCache?.peek<MessagesConversationsPage>(
                    FloraPreloadKeys.MESSAGES_CONVERSATIONS,
                ) == null &&
                    dataCache?.peek<List<MessagesGroup>>(FloraPreloadKeys.MESSAGES_GROUPS) == null &&
                    dataCache?.peek<MessagesOverlay>(FloraPreloadKeys.MESSAGES_OVERLAY) == null
            },
        )
    }
    var loadError by remember(fixture) {
        mutableStateOf(
            if (fixtureMode) MessagesFixture.initialError(fixture) else false,
        )
    }
    var refreshing by remember { mutableStateOf(false) }
    var selected by remember(fixture) {
        mutableStateOf(MessagesFixture.initialSelection(fixture))
    }
    var selectionMenuOpen by remember(fixture) {
        mutableStateOf(MessagesFixture.initialSelectionMenuOpen(fixture))
    }
    var createMenuOpen by remember(fixture) {
        mutableStateOf(MessagesFixture.initialCreateMenuOpen(fixture))
    }
    var createFolderOpen by remember(fixture) {
        mutableStateOf(MessagesFixture.initialCreateFolderOpen(fixture))
    }
    var createGroupOpen by remember(fixture) {
        mutableStateOf(MessagesFixture.initialCreateGroupOpen(fixture))
    }
    var unlockOpen by remember(fixture) {
        mutableStateOf(MessagesFixture.initialUnlockOpen(fixture))
    }
    var notice by remember { mutableStateOf<MessagesNotice?>(null) }
    var pendingBulkDelete by remember { mutableStateOf<MessagesBulkDeletePending?>(null) }
    var pendingFolderDelete by remember { mutableStateOf<MessagesFolder?>(null) }
    var previewByConversation by remember(fixture) {
        mutableStateOf(MessagesFixture.previewStates(fixture))
    }
    var previewWireByConversation by remember(fixture) {
        mutableStateOf<Map<String, String>>(emptyMap())
    }
    var viewerUuid by remember(runtime, dataCache) {
        mutableStateOf<String?>(
            if (fixtureMode) {
                null
            } else {
                dataCache?.peek<String>(FloraPreloadKeys.MESSAGES_VIEWER_UUID)
            },
        )
    }

    val copy = messagesCopy(strings)
    val fscpBanner = fscpListBanner(fscpState)
    val archivedCount = countArchivedForFolderIcon(
        overlay.archivedByPeer,
        overlay.archivedByConversation,
    )
    val visibleFolders = visibleChatFolders(
        archivedCount,
        overlay.entities,
        strings.get("mobile.messages.archive_label"),
    )
    val customFolderCount = overlay.entities.size
    val activeFolder = normalizeChatListFolder(
        folderState,
        archivedCount,
        overlay.entities.map { it.id }.toSet(),
    )
    // Row lists depend only on list/overlay/sort inputs; preview updates must not re-sort them.
    val rowsFor: (String) -> List<MessagesListRow> = remember(
        conversations,
        groups,
        overlay,
        sortBy,
    ) {
        val archivedByPeer = overlay.archivedByPeer
        val archivedByConversation = overlay.archivedByConversation
        val membershipByFolderId = overlay.entities.associate { it.id to it.memberPeerUuids }
        val build: (String) -> List<MessagesListRow> = { folderId ->
            buildMessagesListRows(
                conversations = conversations,
                groups = groups,
                folder = folderId,
                sortBy = sortBy,
                archivedByPeer = archivedByPeer,
                archivedByConversation = archivedByConversation,
                membershipByFolderId = membershipByFolderId,
            )
        }
        build
    }
    val listRows = remember(rowsFor, activeFolder) { rowsFor(activeFolder) }
    val hasSearch = search.trim().isNotEmpty()
    val searchRows = if (hasSearch) {
        searchMessagesListRows(listRows, search, copy)
    } else {
        emptyList()
    }
    val selectedDms = selectedDmConversations(selected, conversations)
    val selectedGroups = selectedGroupChats(selected, groups)
    val selectionKind = messagesSelectionKind(selectedDms.size, selectedGroups.size)
    val selectionAnyMuted = selectionAnyMuted(selectedDms, overlay.mutedByPeer)
    val selectionArchived = selectionAllArchived(
        selectedDms,
        selectedGroups,
        overlay.archivedByPeer,
        overlay.archivedByConversation,
    )

    fun closeMenus() {
        sortOpen = false
        createMenuOpen = false
        selectionMenuOpen = false
    }

    fun clearSelection() {
        selected = null
        selectionMenuOpen = false
    }

    fun closeSearch() {
        focusManager.clearFocus()
        search = ""
        searchActive = false
    }

    fun openConversation(row: MessagesListRow) {
        closeMenus()
        runtime.navigator.navigate(
            FloraRoute(
                FloraSurface.MESSAGES_THREAD,
                mapOf(FloraDeepLinks.PARAM_CONVERSATION_UUID to messagesRowUuid(row)),
            ),
        )
    }

    fun enterSelection(conversationUuid: String) {
        closeMenus()
        search = ""
        searchActive = false
        selected = enterConversationSelection(conversationUuid)
        menu?.close()
    }

    fun toggleSelection(conversationUuid: String) {
        selected = toggleConversationSelection(selected, conversationUuid)
    }

    fun showAlert(alert: MessagesAlertCopy) {
        notice = MessagesNotice(alert.titleKey, alert.bodyKey)
    }

    fun onBannerAction() {
        val banner = fscpListBanner(fscpState) ?: return
        when (banner.action) {
            FscpBannerAction.ENTER_PASSWORD -> {
                controller.resetUnlock()
                unlockOpen = true
            }
            FscpBannerAction.PUBLISH -> scope.launch {
                controller.publishOrRetryBootstrap(autoPublishOnMismatch = true)
            }
            FscpBannerAction.RETRY -> scope.launch {
                controller.publishOrRetryBootstrap(autoPublishOnMismatch = false)
            }
            FscpBannerAction.CHECK -> scope.launch {
                controller.retryProvisioning()
            }
            null -> Unit
        }
    }

    fun previewForRow(row: MessagesListRow): String? {
        if (row !is MessagesListRow.Dm) return null
        val wire = messagesPreviewWire(row.conversation) ?: return null
        if (!fixtureMode && previewWireByConversation[row.conversation.conversationUuid] != wire) {
            return null
        }
        val state = previewByConversation[row.conversation.conversationUuid] ?: return null
        return fscpPreviewDisplay(state, strings)
    }

    suspend fun fetchAll(force: Boolean = false): Boolean {
        val cache = if (fixtureMode) null else dataCache
        val (page, loadedGroups, loadedOverlay) = loadConcurrently(
            {
                cache.fetchOrLoad(
                    FloraPreloadKeys.MESSAGES_CONVERSATIONS,
                    force = force,
                ) { api.loadConversations() }
            },
            {
                cache.fetchOrLoad(
                    FloraPreloadKeys.MESSAGES_GROUPS,
                    force = force,
                ) { api.listGroups() }
            },
            {
                cache.fetchOrLoad(
                    FloraPreloadKeys.MESSAGES_OVERLAY,
                    force = force,
                ) { api.getOverlay() }
            },
        )
        if (page != null) conversations = page.items
        if (loadedGroups != null) groups = loadedGroups
        if (loadedOverlay != null) overlay = loadedOverlay
        return page != null && loadedGroups != null && loadedOverlay != null
    }

    LaunchedEffect(fixtureMode, controller, sessionAuthenticated) {
        if (!fixtureMode && sessionAuthenticated) controller.refreshBootstrapState()
    }
    FscpBootstrapAutoRetry(
        controller = controller,
        initialCheck = fscpState.initialCheck,
        fixtureMode = fixtureMode,
        sessionAuthenticated = sessionAuthenticated,
        scope = scope,
    )

    LaunchedEffect(fixtureMode, dataCache) {
        if (!fixtureMode) {
            val ok = fetchAll()
            loadError = !ok
            loading = false
        }
    }

    LaunchedEffect(fixtureMode, conversations, fscpReadiness, fscpChecking) {
        if (fixtureMode) return@LaunchedEffect
        val owner = viewerUuid ?: if (fscpChecking) {
            // Persisted legacy-unreadable verdicts must hide the decrypt placeholder before the
            // initial check settles; the stored session owner answers without FFI or network.
            withContext(Dispatchers.IO) { runtime.storedSessionOwner() }
                ?.trim()
                ?.takeIf { it.isNotEmpty() }
        } else {
            loadFloraViewerUuid(dataCache, profileApi) { api.viewerUserUuid() }?.also { viewerUuid = it }
        }
        val targets = messagesPreviewTargets(conversations)
        val matching = messagesPreviewsMatchingWires(
            targets = targets,
            previews = previewByConversation,
            resolvedWireByConversation = previewWireByConversation,
        )
        // Seed terminal previews (including persisted legacy-unreadable verdicts) before the
        // gated decrypt pass so re-entry and refresh never show a decrypt placeholder for a closed
        // row and skip its FFI/history calls.
        val seeded = if (owner != null) {
            withContext(Dispatchers.IO) {
                messagesPreviewsWithCache(
                    targets = targets,
                    current = matching,
                    cachedPreview = { wire ->
                        runtime.fscpMessageCache.getTerminalPreview(owner, wire)
                    },
                )
            }
        } else {
            matching
        }
        if (seeded !== previewByConversation) previewByConversation = seeded
        val seededWires = messagesPreviewWires(targets, seeded)
        if (seededWires != previewWireByConversation) previewWireByConversation = seededWires
        // Decrypt previews only after the initial check lands; `fscpChecking` is a key so a locked
        // verdict (readiness stays locked) still reloads once the check stops polling.
        if (fscpChecking) return@LaunchedEffect
        resolveMessagesPreviews(
            targets = targets,
            initial = seeded,
            onPreview = { next ->
                previewByConversation = next
                previewWireByConversation = messagesPreviewWires(targets, next)
            },
            loadPreview = { wire -> controller.loadPreview(owner, wire) },
        )
    }

    LaunchedEffect(activeFolder) {
        if (folderState != activeFolder) folderState = activeFolder
    }

    fun onRefresh() {
        if (refreshing) return
        refreshing = true
        scope.launch {
            if (fixtureMode) {
                delay(250)
            } else {
                val ok = fetchAll(force = true)
                if (ok) {
                    loadError = false
                } else if (conversations.isEmpty() && groups.isEmpty()) {
                    loadError = true
                }
            }
            refreshing = false
        }
    }

    fun bulkMute() {
        selectionMenuOpen = false
        val dms = selectedDms
        val groupsSelected = selectedGroups
        if (dms.isEmpty()) {
            showAlert(groupSkippedAlert(MessagesGroupSkipAction.MUTE, hasDms = false))
            return
        }
        val peerUuids = dms.map { it.otherUserUuid }.toSet()
        // Temporary mute TTL storage is not mirrored yet; both forever/temporary mute the peer.
        val nextOverlay = overlay.copy(mutedByPeer = overlay.mutedByPeer + peerUuids)
        overlay = nextOverlay
        if (!fixtureMode) {
            dataCache?.put(FloraPreloadKeys.MESSAGES_OVERLAY, nextOverlay)
            scope.launch {
                try {
                    dms.forEach { item ->
                        api.muteConversation(item.conversationUuid, item.otherUserUuid, true)
                    }
                } finally {
                    dataCache?.invalidate(FloraPreloadKeys.MESSAGES_OVERLAY)
                }
            }
        }
        val skipped = groupsSelected.isNotEmpty()
        clearSelection()
        if (skipped) showAlert(groupSkippedAlert(MessagesGroupSkipAction.MUTE, hasDms = true))
    }

    fun bulkUnmute() {
        selectionMenuOpen = false
        val dms = selectedDms
        val groupsSelected = selectedGroups
        if (dms.isEmpty()) {
            showAlert(groupSkippedAlert(MessagesGroupSkipAction.UNMUTE, hasDms = false))
            return
        }
        val peerUuids = dms.map { it.otherUserUuid }.toSet()
        val nextOverlay = overlay.copy(mutedByPeer = overlay.mutedByPeer - peerUuids)
        overlay = nextOverlay
        if (!fixtureMode) {
            dataCache?.put(FloraPreloadKeys.MESSAGES_OVERLAY, nextOverlay)
            scope.launch {
                try {
                    dms.forEach { item ->
                        api.muteConversation(item.conversationUuid, item.otherUserUuid, false)
                    }
                } finally {
                    dataCache?.invalidate(FloraPreloadKeys.MESSAGES_OVERLAY)
                }
            }
        }
        val skipped = groupsSelected.isNotEmpty()
        clearSelection()
        if (skipped) showAlert(groupSkippedAlert(MessagesGroupSkipAction.UNMUTE, hasDms = true))
    }

    fun bulkAddToFolder(folderId: String) {
        selectionMenuOpen = false
        val customFolders = visibleFolders.filter { it.id != MESSAGES_ARCHIVE_FOLDER_ID }
        if (folderId.isEmpty() || customFolders.isEmpty()) {
            notice = MessagesNotice("mobile.messages.no_folders", "mobile.messages.no_folders_body")
            return
        }
        val dms = selectedDms
        val groupsSelected = selectedGroups
        if (dms.isEmpty()) {
            showAlert(groupSkippedAlert(MessagesGroupSkipAction.FOLDER, hasDms = false))
            return
        }
        val peerUuids = dms.map { it.otherUserUuid }
        val nextOverlay = overlay.copy(
            entities = overlay.entities.map { entity ->
                if (entity.id == folderId) {
                    entity.copy(memberPeerUuids = (entity.memberPeerUuids + peerUuids).distinct())
                } else {
                    entity
                }
            },
        )
        overlay = nextOverlay
        if (!fixtureMode) {
            dataCache?.put(FloraPreloadKeys.MESSAGES_OVERLAY, nextOverlay)
            scope.launch {
                try {
                    dms.forEach { item -> api.addChatFolderMember(folderId, item.otherUserUuid) }
                } finally {
                    dataCache?.invalidate(FloraPreloadKeys.MESSAGES_OVERLAY)
                }
            }
        }
        val skipped = groupsSelected.isNotEmpty()
        clearSelection()
        if (skipped) showAlert(groupSkippedAlert(MessagesGroupSkipAction.FOLDER, hasDms = true))
    }

    fun bulkArchive(archived: Boolean) {
        selectionMenuOpen = false
        val dms = selectedDms
        val groupsSelected = selectedGroups
        if (archived && !canArchiveChatListPeer(archivedCount, customFolderCount)) {
            notice = MessagesNotice(
                "mobile.messages.folders_limit_title",
                "mobile.messages.folders_limit_body",
            )
            return
        }
        if (fixtureMode) {
            val peerUuids = dms.map { it.otherUserUuid }.toSet()
            val groupUuids = groupsSelected.map { it.conversationUuid }.toSet()
            overlay = if (archived) {
                overlay.copy(
                    archivedByPeer = overlay.archivedByPeer + peerUuids,
                    archivedByConversation = overlay.archivedByConversation + groupUuids,
                )
            } else {
                overlay.copy(
                    archivedByPeer = overlay.archivedByPeer - peerUuids,
                    archivedByConversation = overlay.archivedByConversation - groupUuids,
                )
            }
            clearSelection()
            return
        }
        scope.launch {
            var failed = false
            try {
                dms.forEach { item ->
                    if (!api.archiveConversation(item.conversationUuid, item.otherUserUuid, archived)) {
                        if (archived) failed = true
                    }
                }
                groupsSelected.forEach { group ->
                    if (!api.archiveGroup(group.conversationUuid, archived)) {
                        if (archived) failed = true
                    }
                }
            } finally {
                dataCache?.invalidate(FloraPreloadKeys.MESSAGES_OVERLAY)
            }
            if (failed) {
                notice = MessagesNotice(
                    "mobile.messages.folders_limit_title",
                    "mobile.messages.folders_limit_body",
                )
            }
            fetchAll()
            clearSelection()
        }
    }

    fun requestBulkDelete() {
        selectionMenuOpen = false
        val dms = selectedDms
        val groupsSelected = selectedGroups
        if (dms.isEmpty() && groupsSelected.isEmpty()) return
        pendingBulkDelete = MessagesBulkDeletePending(
            copy = bulkDeleteCopy(dms.size, groupsSelected.size),
            dms = dms,
            groups = groupsSelected,
        )
    }

    fun confirmBulkDelete() {
        val pending = pendingBulkDelete ?: return
        pendingBulkDelete = null
        if (fixtureMode) {
            val dmUuids = pending.dms.map { it.conversationUuid }.toSet()
            val groupUuids = pending.groups.map { it.conversationUuid }.toSet()
            conversations = conversations.filterNot { it.conversationUuid in dmUuids }
            groups = groups.filterNot { it.conversationUuid in groupUuids }
            clearSelection()
            return
        }
        scope.launch {
            var failed = false
            try {
                pending.dms.forEach { item ->
                    if (!api.deleteConversation(item.conversationUuid, item.otherUserUuid)) {
                        failed = true
                    }
                }
                pending.groups.forEach { group ->
                    if (!api.leaveGroup(group.conversationUuid)) failed = true
                }
            } finally {
                dataCache?.invalidate(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
                dataCache?.invalidate(FloraPreloadKeys.MESSAGES_GROUPS)
                dataCache?.invalidate(FloraPreloadKeys.MESSAGES_OVERLAY)
            }
            if (failed) {
                notice = MessagesNotice(
                    "mobile.messages.execute_error_title",
                    "mobile.common.try_again",
                )
            } else {
                fetchAll()
                clearSelection()
            }
        }
    }

    fun confirmFolderDelete(folder: MessagesFolder) {
        pendingFolderDelete = null
        val nextOverlay = overlay.copy(entities = overlay.entities.filter { it.id != folder.id })
        overlay = nextOverlay
        if (folderState == folder.id) folderState = MESSAGES_ALL_FOLDER
        clearSelection()
        if (!fixtureMode) {
            dataCache?.put(FloraPreloadKeys.MESSAGES_OVERLAY, nextOverlay)
            scope.launch {
                try {
                    api.deleteChatFolder(folder.id)
                } finally {
                    dataCache?.invalidate(FloraPreloadKeys.MESSAGES_OVERLAY)
                }
            }
        }
    }

    fun handleCreateFolder(name: String, icon: String, memberPeerUuids: List<String>) {
        if (fixtureMode) {
            val entity = MessagesFixture.createdFolder(name, icon, memberPeerUuids)
            overlay = overlay.copy(entities = overlay.entities + entity)
            folderState = entity.id
            clearSelection()
            return
        }
        scope.launch {
            val created = api.createChatFolder(name, icon, memberPeerUuids)
            if (created == null) {
                notice = MessagesNotice(
                    "mobile.messages.create_folder_error",
                    "mobile.messages.folder.create_failed_body",
                )
                return@launch
            }
            dataCache?.invalidate(FloraPreloadKeys.MESSAGES_OVERLAY)
            folderState = created.id
            fetchAll()
        }
    }

    fun handleCreateGroup(title: String, memberUuids: List<String>) {
        if (fixtureMode) {
            groups = groups + MessagesFixture.createdGroup(title, memberUuids.size + 1)
            return
        }
        scope.launch {
            val created = api.createGroup(title, memberUuids)
            if (created == null) {
                notice = MessagesNotice(
                    "mobile.chat.group.default_title",
                    "mobile.chat.group.create_error",
                )
                return@launch
            }
            dataCache?.invalidate(FloraPreloadKeys.MESSAGES_GROUPS)
            dataCache?.invalidate(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
            dataCache?.invalidate(FloraPreloadKeys.MESSAGES_OVERLAY)
            fetchAll()
        }
    }

    val overlaysOpen = createFolderOpen || createGroupOpen || unlockOpen ||
        pendingBulkDelete != null || pendingFolderDelete != null || notice != null
    BackHandler(
        enabled = !overlaysOpen && (
            selectionMenuOpen || selected != null || searchActive || hasSearch ||
                sortOpen || createMenuOpen
            ),
    ) {
        when {
            selectionMenuOpen -> selectionMenuOpen = false
            selected != null -> clearSelection()
            searchActive || hasSearch -> closeSearch()
            sortOpen -> sortOpen = false
            createMenuOpen -> createMenuOpen = false
        }
    }

    val folderPageIds = chatListFolderPageIds(visibleFolders)
    val rowsByFolder = remember(rowsFor, folderPageIds) { folderPageIds.associateWith(rowsFor) }
    val initialFolderIndex = remember(fixture) {
        chatListFolderPageIndex(folderPageIds, activeFolder)
    }
    val folderPager = rememberFloraTabPagerState(
        pageCount = folderPageIds.size,
        initialIndex = initialFolderIndex,
        onCommitIndex = { index ->
            folderPageIds.getOrNull(index)?.let { folderId -> folderState = folderId }
        },
    )
    LaunchedEffect(folderPageIds, activeFolder) {
        folderPager.onPageCountChanged(
            count = folderPageIds.size,
            currentIndex = chatListFolderPageIndex(folderPageIds, activeFolder),
        )
    }

    FloraSurfaceScaffold(
        surface = FloraSurface.MESSAGES,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.fillMaxSize()) {
                MessagesHeader(
                    strings = strings,
                    search = search,
                    onSearchChange = { value ->
                        search = value
                        closeMenus()
                        if (value.trim().isNotEmpty() && selected != null) clearSelection()
                    },
                    searchActive = searchActive,
                    onSearchOpen = {
                        closeMenus()
                        if (selected != null) clearSelection()
                        searchActive = true
                        focusToken += 1
                    },
                    onSearchClose = { closeSearch() },
                    focusToken = focusToken,
                    searchTagIndex = searchTagIndex,
                    onSearchTagSelect = { searchTagIndex = it },
                    selectionCount = selected?.size,
                    onSelectionClose = { clearSelection() },
                    onSelectionMore = {
                        closeMenus()
                        selectionMenuOpen = true
                    },
                    sortBy = sortBy,
                    sortOpen = sortOpen,
                    onSortToggle = {
                        if (!sortOpen) {
                            createMenuOpen = false
                            selectionMenuOpen = false
                            menu?.close()
                        }
                        sortOpen = !sortOpen
                    },
                    folders = visibleFolders,
                    activeFolder = activeFolder,
                    onFolderSelect = { folder ->
                        clearSelection()
                        val nextId = if (activeFolder == folder.id) {
                            MESSAGES_ALL_FOLDER
                        } else {
                            folder.id
                        }
                        val nextIndex = chatListFolderPageIndex(folderPageIds, nextId)
                        folderPager.selectIndex(nextIndex)
                    },
                    onFolderLongPress = { folder ->
                        if (folder.id != MESSAGES_ARCHIVE_FOLDER_ID) {
                            pendingFolderDelete = folder
                        }
                    },
                    onMenu = menu?.let { state ->
                        {
                            closeMenus()
                            state.open()
                        }
                    },
                    onCreate = {
                        closeMenus()
                        menu?.close()
                        createMenuOpen = true
                    },
                )
                if (fscpBanner != null) {
                    MessagesFscpBanner(
                        banner = fscpBanner,
                        strings = strings,
                        onAction = { onBannerAction() },
                    )
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                ) {
                    FloraTabPager(
                        state = folderPager,
                        enabled = !hasSearch,
                        modifier = Modifier.fillMaxSize(),
                    ) { index ->
                        val folderId = folderPageIds.getOrNull(index)
                        if (folderId != null) {
                            FloraPullToRefresh(
                                refreshing = refreshing,
                                onRefresh = { onRefresh() },
                                modifier = Modifier.fillMaxSize(),
                            ) {
                                MessagesListBody(
                                    rows = rowsByFolder[folderId] ?: rowsFor(folderId),
                                    copy = copy,
                                    strings = strings,
                                    selectionMode = selected != null,
                                    selected = selected,
                                    loading = loading,
                                    loadError = loadError,
                                    emptyText = strings.get(
                                        emptyListMessageKey(
                                            hasSearch = false,
                                            totalCount = conversations.size + groups.size,
                                            folder = folderId,
                                        ),
                                    ),
                                    listPaddingBottom = listPaddingBottom,
                                    onOpen = { row -> openConversation(row) },
                                    onToggleSelect = { uuid -> toggleSelection(uuid) },
                                    onEnterSelect = { uuid -> enterSelection(uuid) },
                                    previewFor = { row -> previewForRow(row) },
                                    imageStore = imageStore,
                                )
                            }
                        }
                    }
                    if (hasSearch) {
                        Box(
                            modifier = Modifier
                                .matchParentSize()
                                .background(palette.bg),
                        ) {
                            MessagesListBody(
                                rows = searchRows,
                                copy = copy,
                                strings = strings,
                                selectionMode = false,
                                selected = null,
                                loading = loading,
                                loadError = loadError,
                                emptyText = strings.get("mobile.common.empty_search"),
                                listPaddingBottom = listPaddingBottom,
                                onOpen = { row -> openConversation(row) },
                                onToggleSelect = {},
                                onEnterSelect = { uuid -> enterSelection(uuid) },
                                previewFor = { row -> previewForRow(row) },
                                imageStore = imageStore,
                            )
                        }
                    }
                }
            }

            FloraTabBar(
                selected = FloraTab.MESSAGES,
                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )

            if (sortOpen) {
                MessagesSortMenu(
                    active = sortBy,
                    onSelect = { option ->
                        sortOpen = false
                        sortBy = option
                    },
                    onDismiss = { sortOpen = false },
                    strings = strings,
                )
            }
            if (createMenuOpen) {
                MessagesCreateMenu(
                    onDismiss = { createMenuOpen = false },
                    onFolder = {
                        createMenuOpen = false
                        if (!canCreateChatListFolder(archivedCount, customFolderCount)) {
                            notice = MessagesNotice(
                                "mobile.messages.folders_limit_title",
                                "mobile.messages.folders_limit_create_body",
                            )
                        } else {
                            createFolderOpen = true
                        }
                    },
                    onGroup = {
                        createMenuOpen = false
                        createGroupOpen = true
                    },
                    strings = strings,
                )
            }
            if (selectionMenuOpen && selected != null) {
                MessagesConversationMoreMenu(
                    kind = selectionKind,
                    isMuted = selectionAnyMuted,
                    isArchived = selectionArchived,
                    folderOptions = visibleFolders,
                    onMuteForever = { bulkMute() },
                    onMuteTemporary = { bulkMute() },
                    onUnmute = { bulkUnmute() },
                    onPin = { selectionMenuOpen = false },
                    onAddToFolder = { folderId -> bulkAddToFolder(folderId) },
                    onArchive = { bulkArchive(true) },
                    onUnarchive = { bulkArchive(false) },
                    onDelete = { requestBulkDelete() },
                    onDismiss = { selectionMenuOpen = false },
                    strings = strings,
                )
            }

            if (createFolderOpen) {
                MessagesCreateFolderSheet(
                    visible = true,
                    strings = strings,
                    conversations = conversations,
                    onClose = { createFolderOpen = false },
                    onCreate = { name, icon, members ->
                        handleCreateFolder(name, icon, members)
                    },
                    imageStore = imageStore,
                )
            }
            if (createGroupOpen) {
                MessagesCreateGroupSheet(
                    visible = true,
                    strings = strings,
                    conversations = conversations,
                    onClose = { createGroupOpen = false },
                    onCreated = { title, members -> handleCreateGroup(title, members) },
                    imageStore = imageStore,
                )
            }
            if (unlockOpen) {
                MessagesFscpUnlockSheet(
                    visible = true,
                    strings = strings,
                    unlockState = fscpState.unlock,
                    onClose = {
                        unlockOpen = false
                        controller.resetUnlock()
                    },
                    onSubmit = { password -> controller.unlockWithPassword(password) },
                )
            }

            val bulk = pendingBulkDelete
            if (bulk != null) {
                BackHandler { pendingBulkDelete = null }
                val title = bulk.copy.titleCount?.let { count ->
                    strings.format(bulk.copy.titleKey, "count" to count.toString())
                } ?: strings.get(bulk.copy.titleKey)
                FloraConfirmDialog(
                    title = title,
                    message = strings.get(bulk.copy.bodyKey),
                    confirmLabel = strings.get(bulk.copy.actionKey),
                    onConfirm = { confirmBulkDelete() },
                    onDismiss = { pendingBulkDelete = null },
                    destructive = true,
                    testTag = "messages_bulk_delete_dialog",
                )
            }
            val folderDelete = pendingFolderDelete
            if (folderDelete != null) {
                BackHandler { pendingFolderDelete = null }
                FloraConfirmDialog(
                    title = strings.get("mobile.messages.folder_delete_title"),
                    message = strings.format(
                        "mobile.messages.folder_delete_body",
                        "name" to folderDeleteBodyArg(folderDelete),
                    ),
                    confirmLabel = strings.get("mobile.common.delete"),
                    onConfirm = { confirmFolderDelete(folderDelete) },
                    onDismiss = { pendingFolderDelete = null },
                    destructive = true,
                    testTag = "messages_folder_delete_dialog",
                )
            }
            val currentNotice = notice
            if (currentNotice != null) {
                MessagesNoticeDialog(
                    title = strings.get(currentNotice.titleKey),
                    body = strings.get(currentNotice.bodyKey),
                    onDismiss = { notice = null },
                )
            }
        }
    }
}

private fun messagesRowUuid(row: MessagesListRow): String = when (row) {
    is MessagesListRow.Dm -> row.conversation.conversationUuid
    is MessagesListRow.GroupChat -> row.group.conversationUuid
}

@Composable
private fun MessagesListBody(
    rows: List<MessagesListRow>,
    copy: MessagesCopy,
    strings: FloraStrings,
    selectionMode: Boolean,
    selected: Set<String>?,
    loading: Boolean,
    loadError: Boolean,
    emptyText: String,
    listPaddingBottom: Dp,
    onOpen: (MessagesListRow) -> Unit,
    onToggleSelect: (String) -> Unit,
    onEnterSelect: (String) -> Unit,
    previewFor: (MessagesListRow) -> String? = { null },
    imageStore: FloraImageStore? = null,
) {
    val listState = rememberLazyListState()
    FloraListScrollActivity(listState, listState)
    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(bottom = listPaddingBottom),
    ) {
        if (rows.isEmpty()) {
            item(key = "messages_hint") {
                when {
                    loading -> MessagesLoadingHint(strings)
                    loadError -> MessagesEmptyHint(strings.get("mobile.messages.load_error"))
                    else -> MessagesEmptyHint(emptyText)
                }
            }
        } else {
            items(rows, key = { it.key }) { row ->
                val uuid = messagesRowUuid(row)
                MessagesConversationRow(
                    row = row,
                    copy = copy,
                    strings = strings,
                    selectionMode = selectionMode,
                    selected = selected?.contains(uuid) == true,
                    onOpen = { onOpen(row) },
                    onToggleSelect = { onToggleSelect(uuid) },
                    onEnterSelect = { onEnterSelect(uuid) },
                    previewOverride = previewFor(row),
                    imageStore = imageStore,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
/** Registers the `messages` list and `messages_thread` surfaces. */
fun registerMessagesScreens(registry: FloraScreenRegistry) {
    registry.register(
        FloraSurface.MESSAGES,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                MessagesScreen(runtime)
            }
        },
    )
    registry.register(
        FloraSurface.MESSAGES_THREAD,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                MessagesThreadScreen(runtime, route)
            }
        },
    )
}
