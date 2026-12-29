for way in default ephemeral; do for address in '' 127.0.0.1:4831; do
  echo "## try $way, inspector '$address'"
  [ -z "$address" ] && unset WEBKIT_INSPECTOR_HTTP_SERVER || export WEBKIT_INSPECTOR_HTTP_SERVER=$address
  /usr/bin/python3 probe/context.py $way & child=$!
  for i in 1 2 3 4 5 6 7 8; do sleep 0.5; kill -0 $child 2> /dev/null || break; done
  if kill -0 $child 2> /dev/null; then
    echo "## stuck"; sudo gdb -p $child -batch -ex 'thread apply all bt 14' 2> /dev/null | grep '^#\|^Thread' | head -60; kill -9 $child
  fi
done; done
