package lol.cutout.ffitest

import android.view.View
import android.view.ViewGroup

/** Depth-first traversal of [root] and all of its descendant views. */
fun viewTree(root: View): Sequence<View> = sequence {
    yield(root)
    if (root is ViewGroup) {
        for (index in 0 until root.childCount) {
            yieldAll(viewTree(root.getChildAt(index)))
        }
    }
}
