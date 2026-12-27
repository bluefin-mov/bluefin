package org.bluefin.android

import android.annotation.SuppressLint
import android.graphics.Color
import android.view.View
import android.webkit.*
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView

/** A separate MA-owned browser surface: no app port, native bridge, app headers or file access. */
@SuppressLint("SetJavaScriptEnabled")
@Composable internal fun MusicAssistantManagement(server: String, done: ()->Unit) {
    var surface by remember { mutableStateOf<WebView?>(null) }
    var issue by remember { mutableStateOf<String?>(null) }
    BackHandler { val view=surface;if(view?.canGoBack()==true)view.goBack() else done() }
    DisposableEffect(server) { onDispose { surface?.apply{stopLoading();webChromeClient=null;webViewClient=WebViewClient();removeAllViews();destroy()};surface=null } }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(horizontal=16.dp),horizontalArrangement=Arrangement.SpaceBetween) {
            TextButton(onClick=done){Text("Back to Music Assistant")}
            Text("Provider settings",style=MaterialTheme.typography.titleMedium)
        }
        Text(server,modifier=Modifier.padding(horizontal=16.dp),style=MaterialTheme.typography.bodySmall)
        Text("Sign in directly to your Music Assistant server. This page receives no Bluefin credentials or native access.",modifier=Modifier.padding(horizontal=16.dp),style=MaterialTheme.typography.bodySmall)
        issue?.let{Text(it,modifier=Modifier.padding(16.dp),color=MaterialTheme.colorScheme.error)}
        AndroidView(modifier=Modifier.fillMaxWidth().weight(1f),factory={context->WebView(context).apply {
            surface=this
            setBackgroundColor(Color.BLACK)
            importantForAutofill=View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
            isSaveEnabled=false
            settings.apply {
                javaScriptEnabled=true;domStorageEnabled=true;allowFileAccess=false;allowContentAccess=false
                mixedContentMode=WebSettings.MIXED_CONTENT_NEVER_ALLOW;safeBrowsingEnabled=true
                javaScriptCanOpenWindowsAutomatically=false;setSupportMultipleWindows(false)
                setGeolocationEnabled(false);mediaPlaybackRequiresUserGesture=true
            }
            CookieManager.getInstance().setAcceptThirdPartyCookies(this,false)
            webChromeClient=object:WebChromeClient(){
                override fun onPermissionRequest(request:PermissionRequest)=request.deny()
                override fun onShowFileChooser(view:WebView,callback:ValueCallback<Array<android.net.Uri>>,params:FileChooserParams)=false
                override fun onGeolocationPermissionsShowPrompt(origin:String,callback:GeolocationPermissions.Callback){callback.invoke(origin,false,false)}
            }
            webViewClient=object:WebViewClient(){
                override fun shouldOverrideUrlLoading(view:WebView,request:WebResourceRequest):Boolean {
                    val allowed=musicAssistantUiRoute(server,request.url.toString())
                    if(!allowed)issue="Navigation outside this Music Assistant server is blocked."
                    return !allowed
                }
                override fun shouldInterceptRequest(view:WebView,request:WebResourceRequest):WebResourceResponse? =
                    if(musicAssistantUiRoute(server,request.url.toString()))null else WebResourceResponse("text/plain","UTF-8",403,"Blocked",emptyMap(),null)
                override fun onReceivedError(view:WebView,request:WebResourceRequest,error:WebResourceError){if(request.isForMainFrame)issue="The Music Assistant page could not load. Check its HTTPS address and certificate."}
                override fun onReceivedHttpError(view:WebView,request:WebResourceRequest,response:WebResourceResponse){if(request.isForMainFrame)issue="The Music Assistant server refused this page. Sign in or check its configuration."}
                override fun onRenderProcessGone(view:WebView,detail:RenderProcessGoneDetail):Boolean { if(surface===view)surface=null;issue="The provider page closed. Return to Music Assistant and open it again.";view.destroy();return true }
            }
            setDownloadListener { _,_,_,_,_->issue="Downloads are unavailable in provider settings." }
            loadUrl(checkNotNull(musicAssistantHttps(server)))
        }})
    }
}
