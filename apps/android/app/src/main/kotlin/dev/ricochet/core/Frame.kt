package dev.ricochet.core

data class Frame(val width: Int,val height: Int,val pixels: IntArray) { init { require(width>0 && height>0 && pixels.size>=width*height) } }
