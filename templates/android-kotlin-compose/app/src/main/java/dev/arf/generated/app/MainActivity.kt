/*
 * ARF template entry point (P6-01).
 * Provenance: ARF templates/android-kotlin-compose. The generator (P6-02)
 * replaces placeholder navigation with the spec-derived navigation graph.
 */
package dev.arf.generated.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            TemplatePlaceholder()
        }
    }
}

@Composable
fun TemplatePlaceholder() {
    Text(text = "ARF template placeholder")
}
