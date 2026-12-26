package social.flora.mobile.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

private enum class ClearMarksState { IDLE, BUSY, DONE }

/** RN `FeedSettingsTab`: recommendations, feed content and hidden/not-interested. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SettingsFeedContent(
    strings: FloraStrings,
    draft: SettingsFeedDraft,
    listPaddingBottom: Dp,
    saveError: String?,
    saveSuccess: String?,
    fixtureMode: Boolean,
    api: SettingsApi,
    onDraftChange: (SettingsFeedDraft) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val scrollState = rememberScrollState()
    val scope = rememberCoroutineScope()
    var clearState by remember { mutableStateOf(ClearMarksState.IDLE) }
    var clearError by remember { mutableStateOf<String?>(null) }
    var hiddenOpen by remember { mutableStateOf(false) }

    Box(modifier = modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(scrollState)
                .padding(
                    start = sPx(15).dp,
                    end = sPx(15).dp,
                    top = sPx(15).dp,
                    bottom = listPaddingBottom,
                ),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = sPx(15).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                if (!saveError.isNullOrEmpty()) {
                    SettingsFeedbackText(saveError, error = true)
                }
                if (!saveSuccess.isNullOrEmpty()) {
                    SettingsFeedbackText(saveSuccess, error = false, success = true)
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_feed.recommendations"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        SettingsSelectField(
                            label = strings.get("mobile.settings_feed.freshness"),
                            value = draft.freshness.value,
                            options = FeedFreshness.entries.map {
                                SettingsSelectOption(it.value, strings.get(it.labelKey))
                            },
                            onSelect = { value ->
                                onDraftChange(draft.copy(freshness = FeedFreshness.fromValue(value)))
                            },
                        )
                        SettingsSelectField(
                            label = strings.get("mobile.settings_feed.exploration"),
                            value = draft.exploration.value,
                            options = FeedExploration.entries.map {
                                SettingsSelectOption(it.value, strings.get(it.labelKey))
                            },
                            onSelect = { value ->
                                onDraftChange(draft.copy(exploration = FeedExploration.fromValue(value)))
                            },
                        )
                        SettingsSelectField(
                            label = strings.get("mobile.settings_feed.author_diversity"),
                            value = draft.authorDiversity.value,
                            options = FeedAuthorDiversity.entries.map {
                                SettingsSelectOption(it.value, strings.get(it.labelKey))
                            },
                            onSelect = { value ->
                                onDraftChange(
                                    draft.copy(authorDiversity = FeedAuthorDiversity.fromValue(value)),
                                )
                            },
                        )
                        SettingsSelectField(
                            label = strings.get("mobile.settings_feed.seen_posts"),
                            value = draft.seenPosts.value,
                            options = FeedSeenPostsMode.entries.map {
                                SettingsSelectOption(it.value, strings.get(it.labelKey))
                            },
                            onSelect = { value ->
                                onDraftChange(draft.copy(seenPosts = FeedSeenPostsMode.fromValue(value)))
                            },
                        )
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_feed.feed_content"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        SettingsToggleCard(
                            title = strings.get("mobile.settings_feed.reposts"),
                            description = strings.get("mobile.settings_feed.reposts_hint"),
                            checked = draft.showReposts,
                            onCheckedChange = { value ->
                                onDraftChange(draft.copy(showReposts = value))
                            },
                        )
                        SettingsToggleCard(
                            title = strings.get("mobile.settings_feed.community_posts"),
                            description = strings.get("mobile.settings_feed.community_posts_hint"),
                            checked = draft.communityPosts,
                            onCheckedChange = { value ->
                                onDraftChange(draft.copy(communityPosts = value))
                            },
                        )
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_feed.hidden_title"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        SettingsSectionHint(strings.get("mobile.settings_feed.hidden_hint"))
                        FlowRow(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(top = sPx(5).dp),
                            horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                        ) {
                            SettingsSoftButton(
                                label = strings.get("mobile.settings_feed.hidden_button"),
                                onClick = { hiddenOpen = true },
                            )
                            val resetLabel = if (clearState == ClearMarksState.DONE) {
                                strings.get("mobile.settings_feed.reset_done")
                            } else {
                                strings.get("mobile.settings_feed.reset_marks")
                            }
                            SettingsSoftButton(
                                label = resetLabel,
                                enabled = clearState == ClearMarksState.IDLE,
                                onClick = {
                                    clearError = null
                                    clearState = ClearMarksState.BUSY
                                    scope.launch {
                                        val ok = if (fixtureMode) {
                                            delay(350)
                                            true
                                        } else {
                                            api.clearNotInterested()
                                        }
                                        if (ok) {
                                            clearState = ClearMarksState.DONE
                                        } else {
                                            clearState = ClearMarksState.IDLE
                                            clearError = strings.get("mobile.settings_feed.reset_error")
                                        }
                                    }
                                },
                            )
                        }
                        val clearErr = clearError
                        if (!clearErr.isNullOrEmpty()) {
                            SettingsFeedbackText(clearErr, error = true)
                        }
                    }
                }
            }
        }

        if (hiddenOpen) {
            SettingsFeedHiddenModal(
                strings = strings,
                fixtureMode = fixtureMode,
                api = api,
                onClose = { hiddenOpen = false },
            )
        }
    }
}

/** RN `SettingsFeedHiddenModal`: hidden authors and dismissed communities lists. */
@Composable
private fun SettingsFeedHiddenModal(
    strings: FloraStrings,
    fixtureMode: Boolean,
    api: SettingsApi,
    onClose: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val scope = rememberCoroutineScope()
    var authors by remember { mutableStateOf<List<SettingsHiddenAuthor>>(emptyList()) }
    var communities by remember { mutableStateOf<List<SettingsHiddenCommunity>>(emptyList()) }
    var loading by remember { mutableStateOf(true) }
    var busyId by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    val cardShape = RoundedCornerShape(sPx(15).dp)
    val rowShape = RoundedCornerShape(sPx(8).dp)

    LaunchedEffect(Unit) {
        if (fixtureMode) {
            authors = SettingsFixture.hiddenAuthors()
            communities = SettingsFixture.hiddenCommunities()
            loading = false
        } else {
            loading = true
            error = null
            val loadedAuthors = api.getHiddenAuthors()
            val loadedCommunities = api.getDismissedCommunities()
            if (loadedAuthors == null || loadedCommunities == null) {
                authors = emptyList()
                communities = emptyList()
                error = strings.get("mobile.settings_feed.hidden_load_error")
            } else {
                authors = loadedAuthors
                communities = loadedCommunities
            }
            loading = false
        }
    }

    fun unhideAuthor(userUuid: String) {
        busyId = userUuid
        error = null
        scope.launch {
            val ok = if (fixtureMode) true else api.unhideAuthor(userUuid)
            if (ok) {
                authors = authors.filterNot { it.userUuid == userUuid }
            } else {
                error = strings.get("mobile.settings_feed.hidden_restore_author_error")
            }
            busyId = null
        }
    }

    fun undismissCommunity(communityId: String) {
        busyId = communityId
        error = null
        scope.launch {
            val ok = if (fixtureMode) true else api.undismissCommunity(communityId)
            if (ok) {
                communities = communities.filterNot { it.communityId == communityId }
            } else {
                error = strings.get("mobile.settings_feed.hidden_restore_community_error")
            }
            busyId = null
        }
    }

    SettingsModal(onDismiss = onClose) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = sPx(30).dp),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .widthIn(max = sPx(320).dp)
                    .clip(cardShape)
                    .background(palette.surfaceElevated)
                    .border(1.dp, palette.border, cardShape)
                    .padding(sPx(30).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                ) {
                    Text(
                        text = strings.get("mobile.settings_feed.hidden_modal_title"),
                        modifier = Modifier.weight(1f),
                        style = rnTextStyle(
                            fontSize = 18,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                            letterSpacing = 0.54,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Box(
                        modifier = Modifier
                            .size(sPx(30).dp)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = onClose,
                            )
                            .semantics { contentDescription = strings.get("mobile.common.close") },
                        contentAlignment = Alignment.Center,
                    ) {
                        Ionicon(name = "close", size = sPx(22).sp, color = palette.gray)
                    }
                }
                Text(
                    text = strings.get("mobile.settings_feed.hidden_modal_body"),
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        lineHeight = 20,
                    ),
                )
                val modalError = error
                if (!modalError.isNullOrEmpty()) {
                    SettingsFeedbackText(modalError, error = true)
                }
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(max = sPx(360).dp)
                        .verticalScroll(rememberScrollState()),
                ) {
                    if (loading) {
                        Box(
                            modifier = Modifier.fillMaxWidth().padding(vertical = sPx(30).dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            CircularProgressIndicator(
                                color = palette.greenLight,
                                strokeWidth = 2.dp,
                                modifier = Modifier.size(sPx(22).dp),
                            )
                        }
                    } else {
                        HiddenSectionTitle(strings.get("mobile.settings_feed.hidden_authors"))
                        if (authors.isEmpty()) {
                            Text(
                                text = strings.get("mobile.settings_feed.hidden_authors_empty"),
                                modifier = Modifier.padding(bottom = sPx(5).dp),
                                style = rnTextStyle(
                                    fontSize = 13,
                                    weight = FontWeight.Light,
                                    color = palette.overlay(0.35f),
                                ),
                            )
                        } else {
                            authors.forEach { author ->
                                val nick = author.username.replace(Regex("^@+"), "")
                                val label = author.displayName.ifBlank { nick }.ifBlank { "Пользователь" }
                                val busy = busyId == author.userUuid
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(vertical = sPx(10).dp)
                                        .background(Color.Transparent),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                                ) {
                                    Column(
                                        modifier = Modifier.weight(1f),
                                        verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
                                    ) {
                                        Text(
                                            text = label,
                                            style = rnTextStyle(
                                                fontSize = 15,
                                                weight = FontWeight.Light,
                                                color = palette.whiteTemplate,
                                            ),
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        if (nick.isNotEmpty()) {
                                            Text(
                                                text = "@$nick",
                                                style = rnTextStyle(
                                                    fontSize = 12,
                                                    weight = FontWeight.Light,
                                                    color = palette.gray,
                                                ),
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                    Box(
                                        modifier = Modifier
                                            .heightIn(min = sPx(35).dp)
                                            .clip(rowShape)
                                            .background(palette.overlay(0.12f))
                                            .clickable(
                                                interactionSource = remember { MutableInteractionSource() },
                                                indication = null,
                                                enabled = !busy,
                                                role = Role.Button,
                                                onClick = { unhideAuthor(author.userUuid) },
                                            )
                                            .padding(horizontal = sPx(15).dp),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        if (busy) {
                                            CircularProgressIndicator(
                                                color = palette.greenLight,
                                                strokeWidth = 2.dp,
                                                modifier = Modifier.size(sPx(18).dp),
                                            )
                                        } else {
                                            Text(
                                                text = strings.get("mobile.settings_feed.hidden_restore"),
                                                style = rnTextStyle(
                                                    fontSize = 13,
                                                    weight = FontWeight.Light,
                                                    color = palette.greenLight,
                                                ),
                                            )
                                        }
                                    }
                                }
                            }
                        }
                        HiddenSectionTitle(
                            strings.get("mobile.settings_feed.hidden_communities"),
                            modifier = Modifier.padding(top = sPx(15).dp),
                        )
                        if (communities.isEmpty()) {
                            Text(
                                text = strings.get("mobile.settings_feed.hidden_communities_empty"),
                                modifier = Modifier.padding(bottom = sPx(5).dp),
                                style = rnTextStyle(
                                    fontSize = 13,
                                    weight = FontWeight.Light,
                                    color = palette.overlay(0.35f),
                                ),
                            )
                        } else {
                            communities.forEach { community ->
                                val label = community.name.ifBlank { community.slug }
                                    .ifBlank { "Сообщество" }
                                val busy = busyId == community.communityId
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                                ) {
                                    Column(
                                        modifier = Modifier.weight(1f),
                                        verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
                                    ) {
                                        Text(
                                            text = label,
                                            style = rnTextStyle(
                                                fontSize = 15,
                                                weight = FontWeight.Light,
                                                color = palette.whiteTemplate,
                                            ),
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        if (community.slug.isNotEmpty()) {
                                            Text(
                                                text = "/${community.slug}",
                                                style = rnTextStyle(
                                                    fontSize = 12,
                                                    weight = FontWeight.Light,
                                                    color = palette.gray,
                                                ),
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                    Box(
                                        modifier = Modifier
                                            .heightIn(min = sPx(35).dp)
                                            .clip(rowShape)
                                            .background(palette.overlay(0.12f))
                                            .clickable(
                                                interactionSource = remember { MutableInteractionSource() },
                                                indication = null,
                                                enabled = !busy,
                                                role = Role.Button,
                                                onClick = { undismissCommunity(community.communityId) },
                                            )
                                            .padding(horizontal = sPx(15).dp),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        if (busy) {
                                            CircularProgressIndicator(
                                                color = palette.greenLight,
                                                strokeWidth = 2.dp,
                                                modifier = Modifier.size(sPx(18).dp),
                                            )
                                        } else {
                                            Text(
                                                text = strings.get("mobile.settings_feed.hidden_restore"),
                                                style = rnTextStyle(
                                                    fontSize = 13,
                                                    weight = FontWeight.Light,
                                                    color = palette.greenLight,
                                                ),
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun HiddenSectionTitle(text: String, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    Text(
        text = text,
        modifier = modifier.padding(bottom = sPx(5).dp),
        style = rnTextStyle(
            fontSize = 12,
            weight = FontWeight.Light,
            color = palette.gray,
            letterSpacing = 0.36,
        ),
    )
}
