import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.tasks.KotlinCompile

plugins {
    kotlin("jvm") version "2.0.21"
    application
}

// 复用 DangoMusic 的 common/core + common/ui 源码：不复制、不 fork，直接指过去
val dangoCommon = file("../DangoMusic/common")

kotlin {
    jvmToolchain(21)
}

sourceSets {
    main {
        kotlin.setSrcDirs(listOf(
            "src/main/kotlin",
            File(dangoCommon, "core/src/main/kotlin"),
            File(dangoCommon, "ui/src/main/kotlin"),
        ))
        java.setSrcDirs(listOf(
            File(dangoCommon, "core/src/main/java"),
            File(dangoCommon, "ui/src/main/java"),
        ))
        resources.setSrcDirs(listOf(
            "src/main/resources",
            File(dangoCommon, "ui/src/main/resources"),
            File(dangoCommon, "core/src/main/resources"),
        ))
    }
}

dependencies {
    implementation("org.jcraft:jorbis:0.0.17")
    implementation("javazoom:jlayer:1.0.1")
    implementation("com.google.zxing:core:3.3.3")
    implementation("com.google.code.gson:gson:2.10.1")
    implementation("org.apache.logging.log4j:log4j-api:2.20.0")
    // 桌面歌词窗口要设 Windows 的 WS_EX_TRANSPARENT（鼠标穿透），这必须走 Win32 API
    implementation("net.java.dev.jna:jna-platform:5.14.0")

    // 3D 歌词走真的 OpenGL：真透视矩阵 + 深度 + 着色器，Java2D 那条路做不了垂直透视
    implementation("org.lwjgl:lwjgl:3.3.3")
    implementation("org.lwjgl:lwjgl-glfw:3.3.3")
    implementation("org.lwjgl:lwjgl-opengl:3.3.3")
    runtimeOnly("org.lwjgl:lwjgl:3.3.3:natives-windows")
    runtimeOnly("org.lwjgl:lwjgl-glfw:3.3.3:natives-windows")
    runtimeOnly("org.lwjgl:lwjgl-opengl:3.3.3:natives-windows")
    implementation("org.joml:joml:1.10.5")
}

application {
    mainClass.set("me.sorihiko.dango.desktop.MainKt")
}

// 关键：common 里的 event / FlacReader 是 .java，kotlinc 必须能直接读它们的源码
tasks.withType<KotlinCompile>().configureEach {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_21)
        // Kotlin 2.0 的 KotlinCompile 没有 javaSourceRoots 属性，直接把 java 源码根喂给 kotlinc
        freeCompilerArgs.addAll(
            "-Xjvm-default=all",
            "-Xjava-source-roots=" + File(dangoCommon, "core/src/main/java").absolutePath,
        )
    }

}

tasks.withType<JavaCompile>().configureEach {
    options.encoding = "UTF-8"
}

tasks.register("printSrc") {
    doLast {
        println("=== java.srcDirs ===")
        sourceSets["main"].java.srcDirs.forEach { println(it) }
        println("=== kotlin.srcDirs ===")
        sourceSets["main"].kotlin.srcDirs.forEach { println(it) }

    }
}
