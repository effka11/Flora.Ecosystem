package social.flora.mobile.feature.common

import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope

/**
 * Runs two independent loaders concurrently in the caller's structured scope
 * and returns their results in declaration order, so screens apply state with
 * the same order and semantics as sequential calls.
 */
suspend fun <A, B> loadConcurrently(
    first: suspend () -> A,
    second: suspend () -> B,
): Pair<A, B> = coroutineScope {
    val firstDeferred = async { first() }
    val secondDeferred = async { second() }
    firstDeferred.await() to secondDeferred.await()
}

/** Three-loader variant of [loadConcurrently]. */
suspend fun <A, B, C> loadConcurrently(
    first: suspend () -> A,
    second: suspend () -> B,
    third: suspend () -> C,
): Triple<A, B, C> = coroutineScope {
    val firstDeferred = async { first() }
    val secondDeferred = async { second() }
    val thirdDeferred = async { third() }
    Triple(firstDeferred.await(), secondDeferred.await(), thirdDeferred.await())
}
