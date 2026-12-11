pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
        maven("https://maven.aliyun.com/repository/gradle-plugin")
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // supplemental mirror for rate-limited build environments (no-op
        // when mavenCentral answers first); local builds rely on it when
        // Maven Central throttles (429) — see docs/reports/phase6-report.md
        maven("https://maven.aliyun.com/repository/public")
    }
}
rootProject.name = "arf-app"
include(":app")
