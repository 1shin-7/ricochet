import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins { kotlin("jvm") }

val repository = rootDir.resolve("../..").canonicalFile
kotlin {
    compilerOptions { jvmTarget.set(JvmTarget.JVM_17) }
    sourceSets.main { kotlin.srcDir("../app/src/main/kotlin") }
}
java { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }

val nativeDir = providers.gradleProperty("nativeDir")
val hostBridge = tasks.register<Exec>("hostBridge") {
    workingDir(repository)
    commandLine("cargo", "build", "--locked", "-p", "ricochet_jni", "--features", "jvm-test",
        "--target-dir", repository.resolve("target"))
    if (gradle.startParameter.isOffline) environment("CARGO_NET_OFFLINE", "true")
}

fun JavaExec.useBridge(entry: String) {
    if (!nativeDir.isPresent) dependsOn(hostBridge)
    workingDir(repository)
    classpath = sourceSets.main.get().runtimeClasspath
    mainClass.set(entry)
    jvmArgs("--enable-native-access=ALL-UNNAMED")
    systemProperty("java.awt.headless", "true")
    systemProperty("java.library.path", repository.resolve(nativeDir.orElse("target/debug").get()).absolutePath)
}

val nativeChecks = tasks.register<JavaExec>("nativeChecks") {
    group = "verification"
    useBridge("SessionChecksKt")
}
tasks.test { dependsOn(nativeChecks) }

tasks.register<JavaExec>("nativeRegression") {
    group = "verification"
    useBridge("ArchiveChecksKt")
}

tasks.register<JavaExec>("run") {
    mustRunAfter(nativeChecks)
    useBridge("dev.ricochet.replay.MainKt")
}
