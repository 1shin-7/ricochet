import dev.ricochet.replay.replayCapture
import java.io.File

// Each pair gives the recorded trajectory and shot counts before recomputation.
private val recordings = mapOf(
    "Ricochet-1798102756076.zip" to (2004 to 9),
    "Ricochet-1798213912466.zip" to (4999 to 20),
    "Ricochet-1798466005955.zip" to (9168 to 61),
    "Ricochet-1798500684255.zip" to (725 to 2)
)

fun main() {
    val paths = System.getenv("RICOCHET_TEST_ARCHIVES").orEmpty()
        .split(File.pathSeparatorChar).filter(String::isNotBlank)
    require(paths.isNotEmpty()) { "Set RICOCHET_TEST_ARCHIVES to one or more reference archives" }
    for (path in paths) {
        val file = File(path)
        val (traces, shots) = requireNotNull(recordings[file.name]) {
            "No reference counts for ${file.name}. Use :regression:run for other captures."
        }
        val result = replayCapture(file)
        println("${file.name} $result")
        result.requireConsistent(file)
        check(result.traces == traces && result.shots == shots && result.tracedShots == shots) {
            "${file.name} expected $traces paths and $shots shots with a trace, got $result"
        }
    }
}
