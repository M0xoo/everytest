import sys
p='plugins/chromium/src/tab.rs'
s=open(p).read()
a="            for event in next {\n                self.notice(&event);"
assert s.count(a)==1
s=s.replace(a,'''            for event in next {
                if event.method == "Network.loadingFinished" && std::env::var_os("LATE").is_some() {
                    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
                }
                self.notice(&event);''')
open(p,'w').write(s)
