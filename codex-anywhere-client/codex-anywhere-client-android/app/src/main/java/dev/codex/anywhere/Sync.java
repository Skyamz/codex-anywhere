package dev.codex.anywhere;

import android.content.*;
import android.os.*;
import java.util.concurrent.*;
import org.json.*;
import static dev.codex.anywhere.Link.obj;

// All state mutations and UI deliveries happen on the main looper.
final class Sync {
    interface Listener {void changed();void info(String text);void draftFailed();}
    interface Done {void accept(JSONObject data);}
    private static Sync instance;
    static Sync get(Context context){
        if(instance==null)instance=new Sync(context.getApplicationContext());
        return instance;
    }
    private final Vault vault;
    private final Handler main=new Handler(Looper.getMainLooper());
    final ExecutorService io=Executors.newFixedThreadPool(2);
    final ExecutorService thumbnails=Executors.newSingleThreadExecutor();
    private Runnable menuReady;
    private boolean linkStored;
    private long cacheGeneration;
    private final Runnable persist=this::saveSnapshot;
    private void saveSnapshot(){
        Link current=link;JSONObject snapshot=state;
        if(current==null||snapshot==null)return;
        boolean running=snapshot.optBoolean("running");
        if(running&&linkStored)return;
        long generation=++cacheGeneration;
        disk.execute(()->{
            if(link!=current)return;
            JSONObject saved=obj("link",current.pairing());
            try{
                if(!running){
                    JSONObject safe=new JSONObject(snapshot.toString());
                    safe.remove("draft");safe.remove("question");
                    saved.put("state",safe);
                }
                boolean ok=vault.write(saved);
                main.post(()->{
                    if(current==link&&generation==cacheGeneration){
                        linkStored=ok;
                        if(!ok)info("本机缓存写入失败，重启后可能需要重新配对");
                    }
                });
            }catch(JSONException ignored){}
        });
    }
    private final ExecutorService transport=Executors.newFixedThreadPool(2);
    private final ExecutorService disk=Executors.newSingleThreadExecutor();
    private final Runnable tick=this::read;
    Listener ui;
    SyncService service;
    volatile Link link;
    JSONObject state,outbox;
    int queueVersion;
    int pending(){
        JSONArray items=outbox==null?null:outbox.optJSONArray("items");
        return items==null?0:items.length();
    }
    private void updateQueue(JSONObject next){
        if(next==null?outbox!=null:outbox==null||!next.toString().equals(outbox.toString())){
            outbox=next;queueVersion++;
        }
    }
    boolean polling,busy,online,paused,loading=true;
    String status="正在恢复连接",nonce="";
    String operation="";
    private long epoch,rev,mutation;
    int failures;
    private Sync(Context c){
        vault=new Vault(c);
        disk.execute(()->{
            JSONObject saved=vault.read();
            main.post(()->{
                loading=false;
                if(epoch==0&&saved!=null)try{
                    link=new Link(saved.getString("link"),c);
                    state=saved.optJSONObject("state");
                }catch(Exception ignored){vault.clear();}
                wake();
            });
        });
    }
    void wake(){notifyUi();schedule(0);}
    void pause(){
        menuReady=null;paused=!paused;status=paused?"已暂停同步":"正在重连";online=false;wake();
    }
    void attach(Listener listener){ui=listener;if(listener==null)menuReady=null;wake();}
    void notifyUi(){if(ui!=null)ui.changed();}
    void info(String s){if(ui!=null)ui.info(s);}
    void pair(Link next){
        disconnect();
        link=next;loading=false;status="正在连接";wake();
    }
    void disconnect(){
        epoch++;menuReady=null;linkStored=false;main.removeCallbacks(persist);link=null;state=null;updateQueue(null);nonce="";rev=0;failures=0;
        busy=polling=online=paused=false;main.removeCallbacks(tick);
        disk.execute(vault::clear);
        if(service!=null)service.stopSelf();
        notifyUi();
    }
    private void schedule(long ms){
        main.removeCallbacks(tick);
        if((ui!=null||service!=null)&&link!=null&&!paused&&!busy&&!polling)main.postDelayed(tick,ms);
    }
    private void read(){
        if(link==null||paused||polling||busy||(ui==null&&service==null))return;
        polling=true;
        request(obj("op","read","rev",rev),false,data->{
            updateQueue(data.optJSONObject("outbox"));
            JSONObject next=data.optJSONObject("state");
            if(next!=null){
                boolean finished=state!=null&&state.optBoolean("running")&&!next.optBoolean("running");
                state=next;
                if(finished&&pending()==0&&ui==null&&service!=null)service.finished();
                main.removeCallbacks(persist);
                if(!linkStored||finished)saveSnapshot();else main.postDelayed(persist,450);
            }
            rev=data.optLong("rev");nonce=data.optString("nonce");
            online=state!=null&&!nonce.isEmpty();failures=0;
            status=online?(state.optBoolean("demo")?"模拟会话":link.tail?"Tailscale 已连接":"局域网已连接"):"等待主机";
        });
    }
    void action(String op,JSONObject args,Done done){
        if(busy||!online||paused||link==null){info(busy?"正在处理上一项操作":"请等待主机连接");return;}
        mutation++;operation=op;busy=true;notifyUi();
        JSONObject data=obj("op",op,"rev",rev,"nonce",nonce,"text",args.optString("text"));
        if(state!=null&&state.optBoolean("extended")){
            if("send".equals(op))args.remove("text");
            try{data.put("args",args);}catch(JSONException ignored){}
        }
        request(data,true,done);
    }
    private void request(JSONObject data,boolean change,Done done){
        Link current=link;long id=epoch,version=mutation;Listener requester=ui;
        String op=data.optString("op");
        transport.execute(()->{
            try{
                JSONObject result=current.post(data);
                main.post(()->{
                    if(epoch!=id)return;
                    if(change){
                        busy=false;online=false;status="正在同步";
                        if(result.has("outbox"))updateQueue(result.optJSONObject("outbox"));
                        if(paused)status="已暂停同步";
                        if(op.equals("threads")||op.equals("models")||op.equals("modes")||op.equals("tools")){
                            if(!paused&&ui!=null&&ui==requester)
                                menuReady=()->{if(ui==requester)done.accept(result);};
                        }else done.accept(result);
                    }else{
                        polling=false;
                        if(!paused&&!busy&&mutation==version){
                            done.accept(result);
                            Runnable ready=menuReady;menuReady=null;
                            if(online&&ready!=null)ready.run();
                        }
                    }
                    notifyUi();schedule(change||mutation!=version?0:680);
                });
            }catch(Exception error){
                main.post(()->{
                    if(epoch!=id)return;
                    if(change)busy=false;else polling=false;
                    if(paused)return;
                    if(!change&&(busy||mutation!=version)){schedule(0);return;}
                    Link.Failure fail=error instanceof Link.Failure?(Link.Failure)error:null;
                    if(fail!=null&&fail.code==401){disconnect();info(fail.getMessage());return;}
                    online=false;failures++;
                    if(menuReady!=null&&failures>2){menuReady=null;info("菜单读取中断，请重新打开");}
                    status=fail!=null?fail.getMessage():current.tail?"请检查 Tailscale 和主机共享，正在重试":"连接中断，正在重试";
                    if(change&&"draft".equals(op)&&ui!=null)ui.draftFailed();
                    if(change)info(fail==null?"未确认操作结果，请先核对会话。不会自动重发。":status);
                    notifyUi();schedule(change||fail!=null&&fail.code==503?300:Math.min(6000,800L*failures));
                });
            }
        });
    }
}
