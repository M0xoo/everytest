package org.everytest.shop;

import android.os.Bundle;
import android.webkit.JavascriptInterface;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

/** A page in the app, which says in the log what is done to it. */
public final class Web extends Page {
    private static final String SAYS = "<script>"
            + "const say = text => app.say(text);"
            + "for (const kind of ['click', 'input', 'change', 'submit', 'keydown']) document.addEventListener(kind, event => {"
            + "const of = event.target; say(`${kind} ${of.id || of.localName}`"
            + "+ (kind === 'keydown' ? ` ${event.key}` : kind === 'click' ? '' : ` <${of.value ?? ''}>`)); }, true);"
            + "</script>";

    private static final String SHOP = "<!doctype html><html><head><title>Web shop</title>"
            + "<meta name=viewport content='width=device-width, initial-scale=1'>"
            + "<style>button, input, select, a { display: block; margin: 12px; font-size: 20px }</style></head><body>"
            + "<h1 id=head>Fresh <b>bread</b></h1>"
            + "<form onsubmit='event.preventDefault()'><input id=item name=item placeholder='What do you need?' value=Rye>"
            + "<button id=add class='main big'>Add</button></form>"
            + "<label><input type=checkbox id=organic>Organic only</label>"
            + "<select id=size><option value=s>Small</option><option value=l>Large</option></select>"
            + "<button id=off disabled>Off</button><p id=hidden style='display: none'>Sold out</p>"
            + "<ul><li class=row>Milk</li><li class=row>Fig</li><li class=row>Pear</li></ul>"
            + "<a id=next href='https://shop.test/second'>To the second page</a>"
            + "<div style='height: 1500px'></div><button id=far>Far below</button>"
            + SAYS + "</body></html>";

    private static final String SECOND = "<!doctype html><html><head><title>Second page</title></head><body>"
            + "<h1 id=head>The second page</h1><button id=add>Add</button>" + SAYS + "</body></html>";

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        WebView.setWebContentsDebuggingEnabled(true);
        WebView view = new WebView(this);
        WebSettings settings = view.getSettings();
        settings.setJavaScriptEnabled(true);
        view.addJavascriptInterface(new Object() {
            @JavascriptInterface
            public void say(String text) {
                log(text);
            }
        }, "app");
        view.setWebViewClient(new WebViewClient() {
            @Override
            public android.webkit.WebResourceResponse shouldInterceptRequest(WebView view, android.webkit.WebResourceRequest request) {
                String page = request.getUrl().getPath().equals("/second") ? SECOND : request.getUrl().getPath().equals("/") ? SHOP : "";
                byte[] content = page.getBytes(java.nio.charset.StandardCharsets.UTF_8);
                return new android.webkit.WebResourceResponse("text/html", "utf-8", new java.io.ByteArrayInputStream(content));
            }

            @Override
            public void onPageFinished(WebView view, String address) {
                log("shows " + address);
            }
        });
        view.setFitsSystemWindows(true);
        setContentView(view);
        view.loadUrl("https://shop.test/");
    }
}
