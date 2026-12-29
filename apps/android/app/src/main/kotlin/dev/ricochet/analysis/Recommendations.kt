package dev.ricochet.analysis

import dev.ricochet.core.*
import kotlin.math.*

enum class BouncePriority { FEWER, MORE, FULL }
enum class AimPolicy { TOLERANCE, NEAREST }

data class Face(val edge:Int,val normal:V)

data class Suggestion(val ray:Ray,val target:V,val span:Double,val bounces:Int,val policy:AimPolicy,val faces:List<Face> = emptyList())

data class ReleaseWindow(
    val center:V, val start:V, val end:V, val size:V,
    val openUs:Long, val closeUs:Long, val advice:Suggestion, val ready:Boolean
)
