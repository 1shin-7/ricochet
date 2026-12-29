package dev.ricochet.demo.ui

import dev.ricochet.demo.R
import dev.ricochet.demo.localized
import dev.ricochet.session.Course

internal val Course.localizedName: String
    get() = when (key) {
        "smile" -> localized(R.string.course_smile)
        "gates" -> localized(R.string.course_gates)
        "slopes" -> localized(R.string.course_slopes)
        "shelf" -> localized(R.string.course_shelf)
        "shuttle" -> localized(R.string.course_shuttle)
        "duo" -> localized(R.string.course_duo)
        "wall" -> localized(R.string.course_wall)
        "diamonds" -> localized(R.string.course_diamonds)
        "cross" -> localized(R.string.course_cross)
        else -> name
    }
