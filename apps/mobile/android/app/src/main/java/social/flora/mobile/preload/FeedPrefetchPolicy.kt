package social.flora.mobile.preload

const val PREFETCH_END_THRESHOLD_VIEWPORTS = 2.5

data class PrefetchGateInput(
    val isActivePane: Boolean,
    val isSearching: Boolean,
    val hasNextPage: Boolean,
    val isFetching: Boolean,
    val isStaging: Boolean,
    val hasStagedForTail: Boolean,
    val networkAllowsPrefetch: Boolean,
)

fun shouldStartPrefetch(input: PrefetchGateInput): Boolean = with(input) {
    isActivePane && !isSearching && hasNextPage && !isFetching && !isStaging &&
        !hasStagedForTail && networkAllowsPrefetch
}

fun shouldAttachStaged(hasStagedPage: Boolean, settled: Boolean, force: Boolean): Boolean =
    hasStagedPage && (settled || force)

fun canAttachToTail(currentTailNextCursor: String?, stagedRequestCursor: String?): Boolean =
    !stagedRequestCursor.isNullOrEmpty() && currentTailNextCursor == stagedRequestCursor

data class PrewarmGateInput(
    val isActivePane: Boolean,
    val isSearching: Boolean,
    val networkAllowsPrefetch: Boolean,
)

fun shouldPrewarmStagedPage(input: PrewarmGateInput): Boolean = with(input) {
    isActivePane && !isSearching && networkAllowsPrefetch
}
