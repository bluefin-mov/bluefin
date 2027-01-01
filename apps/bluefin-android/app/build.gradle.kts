import java.net.URI
import java.nio.file.Files
import java.nio.file.LinkOption

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}
// Private package staging supplies this public service origin. Repository defaults stay unconfigured.
val publicCatalogOrigin = providers.gradleProperty("bluefinPublicCatalogOrigin").getOrElse("").trim()
if (publicCatalogOrigin.isNotEmpty()) {
    val origin = URI(publicCatalogOrigin)
    check(origin.scheme == "https" && origin.host != null && origin.rawUserInfo == null &&
        origin.port in setOf(-1, 443) && origin.path.orEmpty() in setOf("", "/") &&
        origin.rawQuery == null && origin.rawFragment == null &&
        publicCatalogOrigin.matches(Regex("https://[A-Za-z0-9.-]+(?::443)?/?"))) {
        "bluefinPublicCatalogOrigin must be an HTTPS origin without credentials, a path, query or fragment"
    }
}
// This is the app distribution identity, never a NAS address or invitation input.
val passkeyRelyingPartyId = providers.gradleProperty("bluefinPasskeyRelyingPartyId").getOrElse("")
if (passkeyRelyingPartyId.isNotEmpty()) {
    val labels = passkeyRelyingPartyId.split('.')
    check(passkeyRelyingPartyId.length in 3..253 && labels.size >= 2 &&
        labels.all { it.matches(Regex("[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?")) } &&
        labels.last().any { it in 'a'..'z' }) {
        "bluefinPasskeyRelyingPartyId must be a lowercase domain without a URL, port, wildcard or trailing dot"
    }
}
val connectDirectory = providers.gradleProperty("bluefinConnectDirectoryJSON").getOrElse("")
check(connectDirectory.toByteArray().size <= 8192) { "The Connect directory configuration is too large." }
val gpuiWebDir = providers.gradleProperty("bluefinGpuiWebDir").orNull?.let {
    require(it.isNotBlank()) { "Pass the directory containing the built Bluefin GPUI web app." }
    file(it)
}
android {
    namespace = "org.bluefin.android"
    compileSdk = 36
    defaultConfig {
        applicationId = "org.bluefin.android"
        minSdk = 26
        targetSdk = 36
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        resValue("string", "bluefin_public_catalog_origin", publicCatalogOrigin)
        resValue("string", "bluefin_passkey_relying_party_id", passkeyRelyingPartyId)
        resValue("bool", "bluefin_gpui_bundled", (gpuiWebDir != null).toString())
        resValue("string", "bluefin_connect_directory_json", connectDirectory.replace("\\", "\\\\").replace("\"", "\\\""))
        versionCode = 1
        versionName = "0.1.0-prealpha"
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }
    buildFeatures { compose = true }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    kotlinOptions { jvmTarget = "17" }
    packaging { jniLibs.useLegacyPackaging = false }
    androidResources { noCompress += "wasm" }
    sourceSets["main"].jniLibs.srcDir(providers.gradleProperty("bluefinJniDir").getOrElse("src/main/jniLibs"))
}

// Only stage the reviewed entry points and notices. Never expose a whole build
// directory (which may contain source maps, private configuration or symlinks).
if (gpuiWebDir != null) {
    val root = gpuiWebDir
    check(!root.resolve("web-admin.txt").exists()) { "Use the app build, without --web-admin." }
    val bundle = mutableMapOf(
        "index.html" to 64 * 1024,
        "mesh-policy.json" to 8 * 1024,
        "bluefin_gpui.js" to 4 * 1024 * 1024,
        "room-mic.js" to 16 * 1024,
        "bluefin_gpui_bg.wasm" to 128 * 1024 * 1024,
        "font-notices.txt" to 4 * 1024 * 1024,
        "walnut.webp" to 512 * 1024,
        "amplifier.webp" to 512 * 1024,
        "furnishings.bin" to 1024 * 1024,
        "nocturne.webp" to 512 * 1024,
        "heritage.bin" to 512 * 1024,
        "heritage.webp" to 512 * 1024,
        "den-360.webp" to 512 * 1024,
        "parlor-360.webp" to 512 * 1024,
        "loft-360.webp" to 512 * 1024,
        "cinema-360.webp" to 512 * 1024,
        "auditorium-360.webp" to 512 * 1024,
        "oled-360.webp" to 512 * 1024,
        "waterfront.webp" to 512 * 1024,
        "still-life.webp" to 512 * 1024,
        "den.webp" to 512 * 1024,
        "parlor.webp" to 512 * 1024,
        "loft.webp" to 512 * 1024,
        "cinema.webp" to 512 * 1024,
    )
    bundle["fixtures.bin"] = 512 * 1024
    for (i in 0..5) bundle["radiance-$i.webp"] = 512 * 1024
    bundle["lunar.bin"] = 128 * 1024
    for (image in listOf("textiles", "coast", "moon-print") +
        (0..10).flatMap { listOf("seat-$it", "upright-$it") }) {
        bundle["$image.webp"] = 512 * 1024
    }
    val module = root.resolve("bluefin_gpui.js")
    check(Files.isRegularFile(module.toPath(), LinkOption.NOFOLLOW_LINKS) && module.length() in 1..4_194_304L) {
        "Missing or invalid Bluefin GPUI web module"
    }
    // wasm-bindgen imports its generated snippets relative to the main module.
    // Keep their directory names and copy only files the module actually imports.
    val imports = Regex("""(?m)^import [^\r\n]*? from ['"]\./(snippets/[^'"]+)['"]""")
    val snippets = imports.findAll(module.readText()).map { it.groupValues[1] }.toSet()
    check(snippets.size <= 64) { "Too many Bluefin GPUI snippet imports" }
    // Keep in sync with GpuiRoute. Only Sports imports a module under site/.
    val snippet = Regex("""snippets/[A-Za-z0-9_-]{1,80}-[0-9a-f]{16}/[A-Za-z0-9_-]{1,96}\.js""")
    val sportsPlayer = Regex("""snippets/bluefin-gpui-[0-9a-f]{16}/site/sports-player\.js""")
    for (path in snippets) {
        check(snippet.matches(path) || sportsPlayer.matches(path)) {
            "Unexpected Bluefin GPUI snippet path"
        }
        bundle[path] = 512 * 1024
    }
    if (snippets.isNotEmpty() || root.resolve("media-worker.js").exists()) {
        bundle["media-worker.js"] = 512 * 1024
    }
    val gpuiAssets = layout.buildDirectory.dir("generated/gpuiAssets")
    // The non-static WebView reads this local file when it opens a paired
    // library. An external bundle cannot substitute its own relay policy.
    val connectPolicy = rootProject.file("../bluefin-universal/mesh-policy.json")
    val verifyBluefinGpui by tasks.registering {
        inputs.file(connectPolicy)
        inputs.files(bundle.keys.map(root::resolve))
        doLast {
            bundle.forEach { (name, limit) ->
                val asset = root.resolve(name)
                check(Files.isRegularFile(asset.toPath(), LinkOption.NOFOLLOW_LINKS) &&
                    asset.canonicalFile == root.canonicalFile.resolve(name) && asset.length() in 1..limit.toLong()) {
                    "Missing or invalid Bluefin GPUI asset: $name"
                }
            }
            check(Files.mismatch(connectPolicy.toPath(), root.resolve("mesh-policy.json").toPath()) == -1L) {
                "Bundle does not match the reviewed Bluefin Connect policy"
            }
            check("bluefin_gpui.js" in root.resolve("index.html").readText() &&
                "bluefin_gpui_bg.wasm" in root.resolve("bluefin_gpui.js").readText()) {
                "Supply the matching Bluefin GPUI index and wasm-bindgen web module."
            }
            val header = root.resolve("bluefin_gpui_bg.wasm").inputStream().use { it.readNBytes(8) }
            check(header.contentEquals(byteArrayOf(0, 97, 115, 109, 1, 0, 0, 0))) { "Invalid Bluefin GPUI WebAssembly header" }
        }
    }
    val syncBluefinGpui by tasks.registering(Sync::class) {
        dependsOn(verifyBluefinGpui)
        bundle.keys.forEach { path ->
            from(root.resolve(path)) { into("gpui/" + path.substringBeforeLast('/', "")) }
        }
        into(gpuiAssets)
    }
    android.sourceSets["main"].assets.srcDir(gpuiAssets)
    tasks.named("preBuild") { dependsOn(syncBluefinGpui) }
}
// Cargo pins the matching JVM component of the Android certificate verifier.
val verifierVersion = providers.fileContents(rootProject.layout.projectDirectory.file("rust/Cargo.lock")).asText.map { lock ->
    val lines = lock.lines()
    val index = lines.indexOf("name = \"rustls-platform-verifier-android\"")
    check(index >= 0) { "Missing Android certificate verifier in Cargo.lock" }
    lines[index + 1].substringAfter('"').substringBefore('"')
}
dependencies {
    implementation("org.rustls:rustls-platform-verifier:${verifierVersion.get()}")
    implementation("androidx.credentials:credentials:1.6.0")
    implementation("androidx.credentials:credentials-play-services-auth:1.6.0")
    implementation(platform("androidx.compose:compose-bom:2025.04.01"))
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.9.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    implementation("androidx.work:work-runtime-ktx:2.10.1")
    implementation("androidx.media3:media3-exoplayer:1.11.2")
    implementation("androidx.media3:media3-exoplayer-hls:1.11.2")
    implementation("androidx.media3:media3-ui:1.11.2")
    implementation("androidx.media3:media3-session:1.11.2")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
}

// Every packaged candidate must carry the portable core for every advertised ABI.
val verifyBluefinNative by tasks.registering {
    val nativeRoot = providers.gradleProperty("bluefinJniDir")
        .map { file(it) }.getOrElse(file("src/main/jniLibs"))
    inputs.dir(nativeRoot)
    doLast {
        listOf("arm64-v8a", "armeabi-v7a", "x86_64").forEach { abi ->
            val library = nativeRoot.resolve("$abi/libbluefin_android.so")
            check(library.isFile && library.length() > 0) {
                "Build the Android Rust core for $abi and supply -PbluefinJniDir"
            }
        }
    }
}
tasks.named("preBuild") { dependsOn(verifyBluefinNative) }

// One canonical legal resource tree; generated copies live in the external build directory.
val legalRoot = rootProject.file("../../docs/legal/bluefin-clients")
val legalAssets = layout.buildDirectory.dir("generated/legalAssets")
val verifyBluefinLegal by tasks.registering {
    doLast {
        val indexes = listOf("aarch64-linux-android", "armv7-linux-androideabi", "x86_64-linux-android")
        check(legalRoot.resolve("first-party/LICENSE").isFile) { "Missing Bluefin legal resources" }
        indexes.forEach { target ->
            val index = legalRoot.resolve("indexes/android-$target.json")
            check(index.isFile) { "Missing license index: $target" }
            val json = groovy.json.JsonSlurper().parse(index) as Map<*, *>
            val references = (json["first_party"] as List<*>) + listOf(json["standard_library_html"]) +
                (json["packages"] as List<*>).flatMap { (it as Map<*, *>)["texts"] as List<*> }
            check(references.isNotEmpty()) { "Empty license index: $target" }
            references.forEach { value ->
                val ref = value as String
                check(!ref.startsWith("/") && ref.none { it in ":\\%?#" }) { "Invalid legal reference" }
                val resource = index.parentFile.resolve(ref).canonicalFile
                check(resource.toPath().startsWith(legalRoot.canonicalFile.toPath()) && resource.isFile && resource.length() > 0) {
                    "Missing or invalid local legal resource: $ref"
                }
            }
        }
    }
}
val syncBluefinLegal by tasks.registering(Sync::class) {
    dependsOn(verifyBluefinLegal)
    from(legalRoot) { into("legal") }
    into(legalAssets)
}
android.sourceSets["main"].assets.srcDir(legalAssets)
tasks.named("preBuild") { dependsOn(syncBluefinLegal) }
