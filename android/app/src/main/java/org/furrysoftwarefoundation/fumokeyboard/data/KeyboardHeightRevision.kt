package org.furrysoftwarefoundation.fumokeyboard.data

/** Reconcile the height pair inside the serialized preference transaction. */
internal fun reconcileKeyboardHeight(
    before: KeyboardSettings,
    requested: KeyboardSettings,
    epochNanos: Long,
): KeyboardSettings {
    var after = requested
    // A settings slider changes only the scale. Assign its identity after all
    // preceding writes, including when the wall clock moved backwards.
    if (after.heightScale != before.heightScale && after.heightRevision == before.heightRevision) {
        after = after.copy(heightRevision = maxOf(epochNanos, before.heightRevision + 1))
    }
    // A delayed native write can still carry unrelated preference changes.
    // Retain those while rejecting only its retired height pair.
    if (after.heightRevision < before.heightRevision) {
        after = after.copy(heightScale = before.heightScale, heightRevision = before.heightRevision)
    }
    return after
}
