import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins { kotlin("jvm"); application }
kotlin { compilerOptions { jvmTarget.set(JvmTarget.JVM_17) } }
java { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }

dependencies {
    implementation(project(":core"))
    implementation(project(":analysis"))
    implementation(project(":dump"))
}

application { mainClass.set("dev.ricochet.replay.MainKt") }

kotlin.sourceSets.test { kotlin.srcDir("../tools") }
val regression by tasks.registering(JavaExec::class) {
    classpath = sourceSets.test.get().runtimeClasspath
    workingDir = rootProject.projectDir
    mainClass.set("ChecksKt")
    providers.gradleProperty("frames").orNull?.let { args(it) }
    providers.gradleProperty("transitions").orNull?.let { systemProperty("transitions",it) }
    providers.gradleProperty("incident").orNull?.let { systemProperty("incident",it) }
    providers.gradleProperty("obstruction").orNull?.let { systemProperty("obstruction",it) }
    providers.gradleProperty("fullCapture").orNull?.let { systemProperty("fullCapture",it) }
}
val samples = rootProject.fileTree("app/src/main/assets") { include("*.jpg") } +
    rootProject.fileTree("tools/fixtures") { include("*.png") }
val checks = listOf("Smoke","VideoRegression","GridRegression","Performance").map { suite ->
    tasks.register<JavaExec>("check$suite") {
        classpath = sourceSets.test.get().runtimeClasspath
        mainClass.set(suite+"Kt")
        val work = layout.buildDirectory.dir("checks/$suite")
        doFirst { workingDir = work.get().asFile.also { it.mkdirs() } }
        if (suite=="VideoRegression") args(rootProject.file("tools/video-fixtures"))
        else args(samples.files.sortedBy { it.name })
    }
}
// All suites have executable JVM entry points and throw on a failed invariant.
tasks.test {
    dependsOn(regression, checks)
    failOnNoDiscoveredTests.set(false)
}
