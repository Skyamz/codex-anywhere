package dev.codex.anywhere;

import android.Manifest;
import android.app.*;
import android.content.*;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.*;
import android.graphics.drawable.*;
import android.net.Uri;
import android.os.*;
import android.text.*;
import android.text.method.PasswordTransformationMethod;
import android.view.*;
import android.view.inputmethod.*;
import android.widget.*;
import java.util.*;
import java.io.*;
import org.json.*;
import static dev.codex.anywhere.Link.obj;

public final class MainActivity extends Activity implements Sync.Listener {
    static final int MATCH=-1,WRAP=-2;
    final int ink=0xff181b20,gray=0xff727880,pale=0xfff3f5f6,line=0xffe4e7ea,green=0xff00826a,white=Color.WHITE;
    Sync sync;
    FrameLayout root,stage;
    LinearLayout page,messages,dock,extras;
    ScrollView scroller;
    EditText key,entry;
    TextView title,subtitle,model,phase,queueBar;
    public void draftFailed(){
        awaitingDraft=false;cancelQueue();
        info("草稿同步未确认，请核对输入后再发送");
    }
    void manageQueue(){
        if(sync.outbox==null)return;
        JSONArray items=sync.outbox.optJSONArray("items");
        if(items==null)return;
        ArrayList<String> labels=new ArrayList<>();ArrayList<Runnable> actions=new ArrayList<>();
        for(int i=0;i<items.length();i++){
            JSONObject row=items.optJSONObject(i);if(row==null)continue;
            String text=Chat.str(row,"text"),file=Chat.str(row,"file");
            String display=(file.isEmpty()?"":"["+file+"] ")+text;
            boolean sending=row.optBoolean("sending");
            labels.add((sending?"提交中":"待发送 "+(i+1))+"  "+display);
            actions.add(()->{
                if(sending){info("正在提交，请核对会话");return;}
                AlertDialog.Builder dialog=new AlertDialog.Builder(this).setTitle("待发送").setMessage(display)
                    .setNegativeButton("返回",null)
                    .setPositiveButton("移出队列",(d,w)->sync.action("unqueue",obj("id",row.optString("id")),r->info("已移出队列")));
                if(!text.isEmpty())dialog.setNeutralButton("复制文字",(d,w)->{
                    if(copy(text))info("已复制");
                });
                dialog.show();
            });
        }
        choose("电脑待发队列",labels,actions);
    }
    void queueStatus(){
        if(queueBar==null)return;
        int n=sync.pending();queueBar.setVisibility(n==0?View.GONE:View.VISIBLE);
        if(n==0)return;
        String error=Chat.str(sync.outbox,"error");
        queueBar.setText(error.isEmpty()?("电脑待发送  "+n+"  ·  查看或取消   ›"):error+"  ›");
        queueBar.setTextColor(error.isEmpty()?green:0xffb23229);
    }
    View send,stop,down,fastIcon,actionGap;
    boolean queued;
    String queuedText,queuedBase,queuedTitle;
    List<Upload> queuedFile;

    boolean awaitingDraft;
    void cancelQueue(){
        stopGeneration++;afterStop=false;if(entry!=null)entry.removeCallbacks(expireStop);
        queued=false;queuedFile=null;queuedText=queuedBase=queuedTitle=null;
    }
    void queue(String text){
        if(!connected||sync.ui!=this||sync.state==null||!entry.getText().toString().equals(text))return;
        queuedText=text;queuedBase=baseline;queuedFile=attachment;
        queuedTitle=sync.state.optString("title");

        queued=true;updateComposer();tryQueue();
    }
    void tryQueue(){
        if(!queued)return;
        if(afterStop&&(sync.failures>0||sync.pending()>0)||sync.ui!=this||sync.paused||sync.state==null||conflict||queuedFile!=attachment||
            !queuedText.equals(entry.getText().toString())||!queuedTitle.equals(sync.state.optString("title"))||
            sync.failures>1||
            (!baseline.equals(queuedBase)&&!baseline.equals(Draft.key(queuedText)))){
            cancelQueue();updateComposer();info("已取消待发送，请核对输入框");return;
        }
        if(sync.busy||!sync.online||sync.state.optBoolean("running"))return;
        cancelQueue();updateComposer();submit();
    }
    void updateComposer(){
        if(!connected||send==null)return;
        boolean running=sync.online&&sync.state!=null&&sync.state.optBoolean("running");
        boolean content=entry.length()>0||attachment!=null;
        stop.setVisibility(running?View.VISIBLE:View.GONE);
        stop.setEnabled(!sync.busy);
        actionGap.setVisibility(running&&content?View.VISIBLE:View.GONE);
        send.setContentDescription(running?"发送并中断，长按排队":"发送");
        send.setVisibility(!running||content?View.VISIBLE:View.GONE);
        send.setAlpha(sync.online&&!sync.busy&&!readingAttachment?1f:.55f);
        String hint=readingAttachment?"正在读取附件…":afterStop?"正在中断，等待发送 · 点此取消发送":queued?"等待当前操作完成后发送 · 点此取消":
            sync.paused?"同步已暂停":sync.busy?"正在同步操作…":
            !sync.online?(sync.failures>1?"无法连接电脑 · 点此重试或重新配对":sync.status):
            sync.state!=null&&sync.state.optJSONObject("question")!=null?"":
            running?(content?"↑ 直接打断发送　长按排队":"正在处理…"):sync.state!=null&&sync.state.optBoolean("blocked")?"请核对电脑端的输入框或附件":"";
        phase.setVisibility(hint.isEmpty()?View.GONE:View.VISIBLE);phase.setText(hint);
        phase.setTextColor(queued?green:gray);
    }
    JSONObject displayed;
    String painted="";
    boolean connected,typing,conflict,followDraft=true;
    String baseline="",pendingDraft=null;
    Runnable pendingSubmit;
    final Runnable pushDraft=()->{
        if(pendingSubmit!=null||queued||sync.pending()>0||!connected||!followDraft||conflict||sync.ui!=this||!rich()||!sync.online||sync.busy||sync.state.optBoolean("running")||sync.state.optBoolean("blocked"))return;
        String local=entry.getText().toString();
        if(Draft.key(local).equals(baseline)||local.getBytes(java.nio.charset.StandardCharsets.UTF_8).length>16000)return;
        awaitingDraft=true;sync.action("draft",obj("text",local,"base",baseline),data->baseline=Draft.key(local));
    };
    void acceptDraft(String next){
        typing=true;entry.setText(next);entry.setSelection(next.length());typing=false;
        baseline=Draft.key(next);conflict=false;
    }
    void draft(JSONObject snapshot){
        if(!rich()||snapshot.isNull("draft"))return;
        String remote=Draft.key(snapshot.optString("draft")),local=Draft.key(entry.getText().toString());
        if(pendingDraft!=null){
            if(remote.equals(pendingDraft)&&snapshot.optBoolean("running"))return;
            pendingDraft=null;
        }
        if(remote.equals(local)){baseline=remote;conflict=false;}
        else if(local.equals(baseline)&&followDraft)acceptDraft(remote);
        else conflict=!remote.equals(baseline)||!followDraft&&!remote.isEmpty();
    }
    int lastWidth;
    boolean readingAttachment;
    static final class Upload {
        final String name,data;
        final Bitmap preview;
        final int bytes;
        Upload(String name,String data,Bitmap preview,int bytes){
            this.name=name;this.data=data;this.preview=preview;this.bytes=bytes;
        }
        JSONObject json(){return obj("name",name,"image",data);}
    }
    List<Upload> attachment,lastStrip;
    int stripOffset;
    void appendUploads(List<Upload> additions){
        ArrayList<Upload> next=attachment==null?new ArrayList<>():new ArrayList<>(attachment);
        next.addAll(additions);
        if(next.size()>6){info("一次最多添加 6 张图片");return;}
        int total=0;
        for(Upload item:next){
            if(next.size()>1&&item.preview==null){info("文件请单独发送，图片可以多选");return;}
            total+=item.bytes;
        }
        if(total>12*1024*1024){info("这组图片合计不能超过 12 MB");return;}
        attachment=next;controls();
    }
    JSONObject download;Link downloadLink;
    final Set<String> opened=new HashSet<>();
    final Map<String,Bitmap> images=new LinkedHashMap<String,Bitmap>(16,.75f,true){
        protected boolean removeEldestEntry(Map.Entry<String,Bitmap> entry){return size()>12;}
    };
    Chat chat;
    Gallery gallery;
    QuestionSheet sheet;
    Glyph decoration(String name,int size,int tint){
        Glyph g=new Glyph(this,name,tint);g.setContentDescription(null);
        g.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        g.setLayoutParams(new LinearLayout.LayoutParams(dp(size),dp(size)));return g;
    }
    boolean copy(String content){
        try{
            getSystemService(android.content.ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Codex",content));
            return true;
        }catch(RuntimeException e){
            info("复制失败，请重试");return false;
        }
    }
    View copyButton(String label,int size,String content){
        boolean command=size==0;
        View button=command?pill(label,ink,Color.TRANSPARENT,()->{}):icon(label,size,gray,Color.TRANSPARENT,()->{});
        if(command){
            TextView text=(TextView)button;
            text.setMinWidth(dp(28)+(int)Math.ceil(text.getPaint().measureText(label)));
        }
        android.graphics.drawable.Drawable normal=button.getBackground();
        Runnable reset=()->{
            button.setBackground(normal);
            if(command){
                TextView text=(TextView)button;text.setText(label);text.setTextColor(ink);
            }else{
                Glyph glyph=(Glyph)button;glyph.pen.setColor(gray);glyph.setName(label);
            }
        };
        button.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        button.setOnClickListener(v->{
            v.removeCallbacks(reset);
            if(!copy(content)){reset.run();return;}
            v.setBackground(bg(0xffe6f6f0,22,0));
            if(command){
                TextView text=(TextView)v;text.setText("✓ 已复制");text.setTextColor(green);
            }else{
                Glyph glyph=(Glyph)v;glyph.pen.setColor(green);glyph.setName("已复制");
            }
            v.animate().cancel();
            v.setScaleX(.86f);v.setScaleY(.86f);
            v.animate().scaleX(1f).scaleY(1f).setDuration(160).start();
            v.postDelayed(reset,1600);
        });
        return button;
    }
    protected void onDestroy(){
        if(gallery!=null)gallery.dialog.dismiss();
        if(sheet!=null)sheet.dialog.dismiss();
        super.onDestroy();
    }
    int dp(float x){return Math.round(x*getResources().getDisplayMetrics().density);}
    GradientDrawable bg(int color,int radius,int border){
        GradientDrawable g=new GradientDrawable();g.setColor(color);g.setCornerRadius(dp(radius));
        if(border!=0)g.setStroke(Math.max(1,dp(.8f)),border);
        return g;
    }
    LinearLayout stack(boolean row){
        LinearLayout v=new LinearLayout(this);v.setOrientation(row?LinearLayout.HORIZONTAL:LinearLayout.VERTICAL);
        if(row)v.setGravity(Gravity.CENTER_VERTICAL);return v;
    }
    void pad(View v,int x,int y){v.setPadding(dp(x),dp(y),dp(x),dp(y));}
    TextView text(String value,int size,int color,boolean bold){
        TextView t=new TextView(this);t.setText(value);t.setTextSize(size);t.setTextColor(color);
        t.setIncludeFontPadding(false);t.setLineSpacing(dp(2),1.04f);
        if(bold)t.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        if(bold&&size>=16)t.setTypeface(Typeface.DEFAULT_BOLD);
        return t;
    }
    TextView pill(String label,int color,int fill,Runnable action){
        TextView t=text(label,14,color,true);t.setGravity(Gravity.CENTER);pad(t,14,9);
        t.setBackground(new RippleDrawable(android.content.res.ColorStateList.valueOf(0x18000000),bg(fill,22,0),null));
        t.setOnClickListener(v->action.run());return t;
    }
    void gap(LinearLayout p,int n){p.addView(new Space(this),dp(n),dp(n));}
    void flex(LinearLayout p,View v){p.addView(v,new LinearLayout.LayoutParams(p.getOrientation()==0?0:MATCH,p.getOrientation()==0?WRAP:0,1));}
    void rule(LinearLayout p){View l=new View(this);l.setBackgroundColor(line);p.addView(l,MATCH,1);}
    ImageView logo(int size){
        ImageView i=new ImageView(this);i.setImageResource(R.drawable.anywhere);i.setLayoutParams(new LinearLayout.LayoutParams(dp(size),dp(size)));return i;
    }
    View icon(String name,int size,int color,int fill,Runnable click){
        View v=new Glyph(this,name,color);v.setContentDescription(name);v.setLayoutParams(new LinearLayout.LayoutParams(dp(size),dp(size)));
        v.setBackground(new RippleDrawable(android.content.res.ColorStateList.valueOf(0x24000000),bg(fill,size,0),null));
        v.setOnClickListener(x->click.run());return v;
    }
    public void onCreate(Bundle b){
        super.onCreate(b);
        sync=Sync.get(this);chat=new Chat(this);
        root=new FrameLayout(this);root.setBackgroundColor(white);
        if(Build.VERSION.SDK_INT>=30){
            getWindow().setDecorFitsSystemWindows(false);
            root.setOnApplyWindowInsetsListener((v,in)->{
                android.graphics.Insets i=in.getInsets(WindowInsets.Type.systemBars()|WindowInsets.Type.ime()|WindowInsets.Type.displayCutout());
                v.setPadding(i.left,i.top,i.right,i.bottom);return in;});
        }
        setContentView(root);
        root.addOnLayoutChangeListener((v,l,t,r,bottom,oldL,oldT,oldR,oldB)->{
            if(lastWidth!=r-l){lastWidth=r-l;if(page!=null)page.setLayoutParams(new FrameLayout.LayoutParams(Math.min(lastWidth,dp(800)),MATCH,Gravity.CENTER_HORIZONTAL));}
        });
        screen();
    }
    protected void onStart(){super.onStart();sync.attach(this);}
    protected void onStop(){
        if(pendingSubmit!=null){entry.removeCallbacks(pendingSubmit);pendingSubmit=null;}
        cancelQueue();painted="";if(entry!=null)entry.removeCallbacks(pushDraft);if(sync.ui==this)sync.attach(null);super.onStop();}
    public void info(String s){Toast.makeText(this,s,Toast.LENGTH_LONG).show();}
    void screen(){
        connected=sync.link!=null;displayed=null;painted="";root.removeAllViews();page=stack(false);
        root.addView(page,new FrameLayout.LayoutParams(lastWidth>0?Math.min(lastWidth,dp(800)):MATCH,MATCH,Gravity.CENTER_HORIZONTAL));
        if(!connected){welcome();return;}
        LinearLayout bar=stack(true);pad(bar,16,10);bar.addView(icon("切换对话",40,ink,pale,this::threads));gap(bar,10);
        LinearLayout titles=stack(false);title=text("Codex Anywhere",17,ink,true);title.setSingleLine();title.setEllipsize(TextUtils.TruncateAt.END);
        subtitle=text("",12,green,false);subtitle.setSingleLine();subtitle.setEllipsize(TextUtils.TruncateAt.END);
        titles.setOnClickListener(v->threads());titles.addView(title);gap(titles,3);titles.addView(subtitle);flex(bar,titles);
        bar.addView(icon("更多",42,ink,pale,this::options));page.addView(bar);rule(page);
        stage=new FrameLayout(this);flex(page,stage);
        scroller=new ScrollView(this);scroller.setFillViewport(true);scroller.setOverScrollMode(View.OVER_SCROLL_IF_CONTENT_SCROLLS);
        messages=stack(false);pad(messages,17,12);scroller.addView(messages,MATCH,WRAP);stage.addView(scroller);
        down=icon("到底部",40,ink,white,()->scrollEnd());down.setElevation(dp(4));down.setVisibility(View.GONE);
        FrameLayout.LayoutParams pos=new FrameLayout.LayoutParams(dp(40),dp(40),Gravity.BOTTOM|Gravity.CENTER_HORIZONTAL);pos.bottomMargin=dp(12);stage.addView(down,pos);
        scroller.setOnScrollChangeListener((View.OnScrollChangeListener)(v,x,y,a,b)->{
            down.setVisibility(nearEnd()?View.GONE:View.VISIBLE);chat.loadVisible();
        });
        phase=text("",13,gray,false);pad(phase,18,5);page.addView(phase);
        queueBar=pill("",green,0xffeaf7f3,this::manageQueue);
        queueBar.setVisibility(View.GONE);queueBar.setMaxLines(2);page.addView(queueBar,MATCH,WRAP);
        extras=stack(false);pad(extras,12,0);page.addView(extras);
        dock=stack(false);dock.setElevation(dp(3));dock.setBackground(bg(white,25,line));pad(dock,8,6);
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(MATCH,WRAP);lp.setMargins(dp(12),dp(6),dp(12),dp(12));page.addView(dock,lp);
        entry=new EditText(this);entry.setTextSize(16);entry.setTextColor(ink);entry.setHintTextColor(0xff8c939a);
        entry.setHint("和 Codex 一起工作");entry.setMaxLines(5);entry.setBackground(null);pad(entry,10,10);
        entry.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE|InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        entry.setImeOptions(EditorInfo.IME_FLAG_NO_EXTRACT_UI|EditorInfo.IME_ACTION_SEND);
        entry.setHorizontallyScrolling(false);
        entry.setOnEditorActionListener((v,a,e)->{if(a==EditorInfo.IME_ACTION_SEND){submit();return true;}return false;});
        entry.setOnKeyListener((v,k,e)->{if(k==KeyEvent.KEYCODE_ENTER&&!e.isShiftPressed()&&e.getDeviceId()!=-1){
            if(e.getAction()==KeyEvent.ACTION_DOWN&&e.getRepeatCount()==0)submit();return true;}return false;});
        dock.addView(entry,MATCH,WRAP);
        LinearLayout tools=stack(true);tools.addView(icon("添加",40,ink,pale,this::add));gap(tools,8);
        fastIcon=decoration("闪电",20,ink);fastIcon.setOnClickListener(v->models());
        fastIcon.setVisibility(View.GONE);tools.addView(fastIcon);
        model=text("当前模型",14,gray,true);model.setSingleLine();model.setEllipsize(TextUtils.TruncateAt.END);pad(model,4,9);
        model.setOnClickListener(v->models());flex(tools,model);gap(tools,5);
        send=icon("发送",40,white,ink,()->submit());tools.addView(send);
        send.setOnLongClickListener(v->{submit(true);return true;});
        actionGap=new Space(this);tools.addView(actionGap,dp(10),1);
        stop=icon("中断",40,white,ink,()->{if(sync.online&&sync.state!=null&&sync.state.optBoolean("running"))sync.action("stop",obj(),r->{});});
        stop.setVisibility(View.GONE);tools.addView(stop);
        phase.setOnClickListener(v->{
            if(queued){cancelQueue();updateComposer();return;}
            if(!sync.online&&!sync.busy&&!sync.paused){
                if(sync.failures<2){sync.wake();return;}
                new AlertDialog.Builder(this).setTitle("无法连接 Windows 助手")
                    .setMessage("请检查电脑是否已开启 Android 手机共享。电脑助手重启后需要重新扫码。重新配对前请先保存未发的文字和附件。")
                    .setNegativeButton("重试",(d,i)->sync.wake())
                    .setPositiveButton("返回配对页",(d,i)->sync.disconnect()).show();
            }
        });dock.addView(tools);
        entry.addTextChangedListener(new TextWatcher(){
            public void beforeTextChanged(CharSequence s,int st,int count,int after){}
            public void onTextChanged(CharSequence s,int st,int before,int count){}
            public void afterTextChanged(Editable e){
                entry.removeCallbacks(pushDraft);
                if(!typing)cancelQueue();updateComposer();
                if(!typing&&followDraft)entry.postDelayed(pushDraft,950);
            }
        });
        entry.setOnFocusChangeListener((v,focus)->{if(focus&&nearEnd())scroller.postDelayed(this::scrollEnd,350);});
        messages.addView(text("正在同步对话…",15,gray,false));
    }
    void welcome(){
        ScrollView scroll=new ScrollView(this);scroll.setFillViewport(true);page.addView(scroll,MATCH,MATCH);
        LinearLayout p=stack(false);pad(p,26,32);p.setGravity(Gravity.CENTER_VERTICAL);scroll.addView(p,MATCH,WRAP);
        p.addView(logo(72));gap(p,22);p.addView(text("Codex Anywhere",29,ink,true));gap(p,8);
        p.addView(text("在手机上继续电脑里的对话",17,gray,false));gap(p,30);
        LinearLayout guide=stack(false);guide.setBackground(bg(0xfff3f7f7,20,0));pad(guide,17,18);
        guide.addView(text("连接 Windows 助手",16,ink,true));gap(guide,11);
        guide.addView(text("同一局域网选择「Android 手机共享」。异地使用时两端先连接 Tailscale，再在电脑助手选择「Tailscale 跨网共享」并扫码。",14,0xff545e63,false));
        p.addView(guide,MATCH,WRAP);gap(p,22);
        TextView scan=pill("扫描配对二维码",white,ink,this::scan);p.addView(scan,MATCH,dp(52));gap(p,20);
        p.addView(text("也可以粘贴完整配对链接",13,gray,false));gap(p,8);
        LinearLayout linebox=stack(true);linebox.setBackground(bg(white,19,line));pad(linebox,6,6);
        key=new EditText(this);key.setSingleLine(true);key.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD);
        key.setTransformationMethod(PasswordTransformationMethod.getInstance());key.setHint("粘贴链接");key.setTextSize(15);key.setBackground(null);
        key.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);key.setImeOptions(EditorInfo.IME_ACTION_GO);
        key.setOnKeyListener((v,k,e)->{if(k!=KeyEvent.KEYCODE_ENTER)return false;if(e.getAction()==KeyEvent.ACTION_DOWN&&e.getRepeatCount()==0)pair(key.getText().toString());return true;});key.setOnEditorActionListener((v,a,e)->{if(a==EditorInfo.IME_ACTION_GO)pair(key.getText().toString());return true;});pad(key,10,4);
        flex(linebox,key);linebox.addView(icon("发送",40,white,green,()->pair(key.getText().toString())));p.addView(linebox,MATCH,WRAP);
        gap(p,22);p.addView(text("配对链接允许操作当前会话。HTTP 传输未加密，请仅在可信网络使用。",12,gray,false));
    }
    void pair(String raw){
        try{Link next=new Link(raw,this);
            new AlertDialog.Builder(this).setTitle("连接到 "+next.host+"？")
              .setMessage(next.tail?"请确认这是自己的 Tailscale 主机。配对链接允许访问对话和操作主机，请勿转发。":"确认这是你的电脑。配对和对话将加密保存在此手机，断开配对后清除。局域网传输使用明文 HTTP。")
              .setNegativeButton("取消",null).setPositiveButton("连接",(d,w)->{
                  key.setText("");getSystemService(InputMethodManager.class).hideSoftInputFromWindow(key.getWindowToken(),0);
                  sync.pair(next);
              }).show();
        }catch(IOException e){info(e.getMessage());}
    }
    void scan(){
        if(checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED)
            requestPermissions(new String[]{Manifest.permission.CAMERA},10);
        else startActivityForResult(new Intent(this,Scanner.class),11);
    }
    public void onRequestPermissionsResult(int r,String[] p,int[] g){
        super.onRequestPermissionsResult(r,p,g);
        if(g.length==0||g[0]!=PackageManager.PERMISSION_GRANTED){info("未授予权限");return;}
        if(r==10)scan();if(r==16)background();
    }
    boolean nearEnd(){return messages.getHeight()-scroller.getHeight()-scroller.getScrollY()<dp(96);}
    void scrollEnd(){scroller.post(()->scroller.scrollTo(0,messages.getBottom()));}
    public void changed(){
        if(updateRows!=null)updateRows.run();
        if(sheet!=null)sheet.update();
        if(gallery!=null&&gallery.origin!=sync.link)gallery.dialog.dismiss();
        if(connected!=(sync.link!=null)){
            savedTexts.clear();savedFiles.clear();cancelQueue();awaitingDraft=false;readingAttachment=false;attachment=lastStrip=null;baseline="";pendingDraft=null;conflict=false;images.clear();opened.clear();download=null;downloadLink=null;chat=new Chat(this);screen();
        }
        if(!connected)return;
        String now=sync.status+"|"+sync.online+"|"+sync.busy+"|"+sync.paused+"|"+Math.min(sync.failures,2)+"|"+sync.queueVersion;
        if(displayed==sync.state&&painted.equals(now)){if(queued)tryQueue();return;}
        painted=now;queueStatus();if(sync.online)messages.post(chat::loadVisible);
        subtitle.setText("●  "+sync.status);subtitle.setContentDescription(sync.status+" "+sync.link.host);subtitle.setTextColor(sync.online?green:gray);
        JSONObject s=sync.state;
        if(sync.online&&!sync.busy||sync.failures>1)awaitingDraft=false;
        updateComposer();
        if(s==null||s==displayed){tryQueue();return;}
        if(displayed!=null&&!s.optString("title").equals(displayed.optString("title"))){
            entry.removeCallbacks(pushDraft);cancelQueue();awaitingDraft=false;pendingDraft=null;
            String old=displayed.optString("title"),next=s.optString("title");
            if(entry.length()>0&&!Draft.key(entry.getText().toString()).equals(baseline))
                savedTexts.put(old,entry.getText().toString());
            if(attachment!=null)savedFiles.put(old,attachment);
            attachment=savedFiles.remove(next);lastStrip=null;
            String restored=savedTexts.remove(next);
            acceptDraft(restored==null?"":restored);
            baseline="";
            if(sheet!=null)sheet.dialog.dismiss();
            download=null;downloadLink=null;images.clear();
            if(gallery!=null)gallery.dialog.dismiss();
            messages.removeAllViews();opened.clear();chat=new Chat(this);displayed=null;
        }
        title.setText(s.optString("title","Codex Anywhere"));
        fastIcon.setVisibility(s.optBoolean("fast")?View.VISIBLE:View.GONE);model.setText((Chat.str(s,"model").isEmpty()?"当前模型":s.optString("model"))+"  ⌄");
        boolean bottom=displayed==null||nearEnd();int y=scroller.getScrollY();
        displayed=s;draft(s);chat.show(s);controls();tryQueue();
        if(bottom)scrollEnd();else scroller.post(()->scroller.scrollTo(0,y));
    }
    long stopGeneration;
    boolean afterStop;
    final Runnable expireStop=()->{
        if(afterStop){cancelQueue();updateComposer();info("未确认停止，新指令未发送，请核对任务状态");}
    };

    void waitSubmit(boolean queueOnly){
        if(pendingSubmit!=null){info("已等待发送，请勿重复点击");return;}
        final String text=entry.getText().toString(),origin=sync.state.optString("title");
        final Link link=sync.link;
        final List<Upload> photos=attachment;
        final long until=android.os.SystemClock.elapsedRealtime()+15000;
        entry.removeCallbacks(pushDraft);
        pendingSubmit=new Runnable(){ public void run(){
            if(isFinishing()||isDestroyed()||sync.ui!=MainActivity.this||sync.link!=link||sync.paused||
               sync.state==null||!origin.equals(sync.state.optString("title"))||
               !text.equals(entry.getText().toString())||photos!=attachment||sync.failures>0||
               android.os.SystemClock.elapsedRealtime()>until){
                pendingSubmit=null;info("等待发送已取消，文字和图片已保留");return;
            }
            if(sync.busy||!sync.online){entry.postDelayed(this,150);return;}
            pendingSubmit=null;submit(queueOnly);
        }};
        entry.postDelayed(pendingSubmit,150);
        info("正在等待同步完成后发送");
    }
    void submit(){submit(false);}
    void submit(boolean queueOnly){
        if(pendingSubmit!=null){info("已等待发送，请勿重复点击");return;}
        if(readingAttachment){info("请等待附件读取完成");return;}
        if(queued){cancelQueue();updateComposer();info("已取消待发送");return;}
        if(sync.state==null||sync.paused){info("请先连接主机并恢复同步");return;}
        String draft=entry.getText().toString();
        if(draft.trim().isEmpty()&&attachment==null)return;
        if(draft.getBytes(java.nio.charset.StandardCharsets.UTF_8).length>16000){info("消息过长，请分段发送");return;}
        if(conflict){
            final String expected=Draft.key(sync.state.optString("draft"));
            confirm("使用手机草稿发送？","电脑上的输入与手机不同。确认后将使用手机内容替换电脑草稿。",()->{
                if(!connected||!sync.online||sync.state==null||sync.state.isNull("draft")||
                   !expected.equals(Draft.key(sync.state.optString("draft")))||!draft.equals(entry.getText().toString())){
                    info("草稿已变化，请再次核对");return;
                }
                baseline=expected;conflict=false;controls();submit(queueOnly);
            });
            return;
        }
        if(sync.state.optJSONObject("question")!=null){info("请先回答当前问题");return;}
        if(sync.failures==0&&(sync.busy||!sync.online)&&
           (awaitingDraft||sync.busy&&!Arrays.asList("send","queue","stop","switch_thread").contains(sync.operation))){
            waitSubmit(queueOnly);return;
        }
        if(!sync.online||sync.busy){info(sync.busy?"正在处理上一项操作":"电脑连接不可用，文字已保留");sync.wake();return;}
        boolean enqueue=sync.state.optBoolean("running")||sync.pending()>0;
        if(enqueue&&sync.outbox==null){
            queue(draft);info("旧版主机仅支持前台等待，切换后台将取消。升级电脑助手可后台排队。");return;
        }
        if(enqueue&&!baseline.isEmpty()){info("请先核对电脑端草稿，未覆盖");return;}
        if(sync.state.optBoolean("blocked")){info("先处理主机上的草稿、问题或附件");return;}
        List<Upload> sentFile=attachment;
        JSONObject args=obj("text",draft,"base",baseline);
        if(sentFile!=null){
            if(sentFile.size()>1&&!sync.state.optBoolean("multiImage")){
                info("多图发送需要 Windows 助手 0.17.0 或更高版本");return;
            }
            if(sentFile.size()==1)args=obj("text",draft,"base",baseline,"image",sentFile.get(0).data,"name",sentFile.get(0).name);
            else{
                JSONArray photos=new JSONArray();
                for(Upload item:sentFile)photos.put(item.json());
                args=obj("text",draft,"base",baseline,"attachments",photos);
            }
        }
        if(!queueOnly&&sync.state.optBoolean("running")){
            if(sync.pending()!=0){
                info("已有待发指令，请先处理队列或长按发送继续排队");return;
            }
            String chatTitle=sync.state.optString("title");
            long generation=stopGeneration;
            entry.removeCallbacks(pushDraft);
            sync.action("stop",obj(),result->{
                if(generation!=stopGeneration||sync.ui!=this||!connected||sync.paused||
                   sync.state==null||!chatTitle.equals(sync.state.optString("title"))||
                   !draft.equals(entry.getText().toString())||attachment!=sentFile||conflict||sync.pending()!=0){
                    info("已请求停止，新指令未发送");return;
                }
                afterStop=true;
                entry.postDelayed(expireStop,12000);
                queue(draft);
            });
            return;
        }
        entry.removeCallbacks(pushDraft);
        sync.action(enqueue?"queue":"send",args,r->{
            if(enqueue)info("已交给电脑排队，可切到后台");
            entry.removeCallbacks(pushDraft);pendingDraft=Draft.key(draft);baseline="";if(entry.getText().toString().equals(draft))acceptDraft("");
            if(attachment==sentFile){attachment=null;}controls();scrollEnd();
        });
    }

    void threads(){
        if(sync.state==null||!sync.online){info("请先连接电脑助手");return;}
        if(!sync.state.has("sidebar")){info("请更新 Windows 助手并重新配对");return;}
        if(!sync.state.optBoolean("sidebar")){info("请在电脑重新开启共享，并允许访问侧栏");return;}
        sync.action("threads",obj(),response->{
            JSONObject result=response.optJSONObject("result");
            JSONArray rows=result==null?null:result.optJSONArray("items");
            if(rows==null||rows.length()==0){info("请在 Codex 展开左侧栏和项目");return;}
            threadPicker(result.optString("from"),rows);
        });
    }
    void switchThread(String from,String next){
        if(sync.state==null||!from.equals(sync.state.optString("title"))){info("对话已变化，请刷新列表");return;}
        if(entry.length()>0||attachment!=null||readingAttachment||queued||awaitingDraft||sync.pending()>0){
            info("请先处理手机草稿、附件或待发消息");return;
        }
        entry.removeCallbacks(pushDraft);
        sync.action("switch_thread",obj("from",from,"title",next),r->{});
    }
    void threadPicker(String from,JSONArray rows){
        if(isFinishing()||isDestroyed()||sync.ui!=this)return;
        getSystemService(InputMethodManager.class).hideSoftInputFromWindow(entry.getWindowToken(),0);
        Dialog dialog=new Dialog(this,android.R.style.Theme_Material_Light_Dialog_NoActionBar);
        LinearLayout panel=stack(false);panel.setBackground(bg(white,23,0));pad(panel,12,12);
        LinearLayout top=stack(true);TextView heading=text("切换对话",18,ink,true);pad(heading,10,8);flex(top,heading);
        top.addView(icon("关闭",40,gray,pale,dialog::dismiss));panel.addView(top);gap(panel,10);
        EditText filter=new EditText(this);filter.setHint("搜索 Codex 侧栏对话");filter.setSingleLine();
        filter.setTextSize(15);filter.setTextColor(ink);filter.setHintTextColor(gray);
        filter.setBackground(bg(pale,14,0));pad(filter,14,10);panel.addView(filter,MATCH,WRAP);gap(panel,8);
        ScrollView scroll=new ScrollView(this);LinearLayout list=stack(false);scroll.addView(list);
        Map<String,ProgressBar> spins=new HashMap<>();
        TextView empty=text("没有匹配的对话",15,gray,false);pad(empty,12,20);empty.setVisibility(View.GONE);
        for(int i=0;i<rows.length();i++){
            JSONObject row=rows.optJSONObject(i);if(row==null)continue;
            String name=row.optString("title");boolean duplicate=row.optBoolean("duplicate"),current=row.optBoolean("current")&&!duplicate;
            LinearLayout line=stack(true);pad(line,12,10);line.setMinimumHeight(dp(50));line.setTag(name.toLowerCase(Locale.ROOT));
            line.setBackground(new RippleDrawable(android.content.res.ColorStateList.valueOf(0x14000000),bg(current?0xffedf8f5:white,14,0),null));
            TextView label=text(name,15,current?green:duplicate?gray:ink,current);
            label.setMaxLines(3);label.setEllipsize(TextUtils.TruncateAt.END);flex(line,label);
            if(!duplicate){
                ProgressBar spin=new ProgressBar(this,null,android.R.attr.progressBarStyleSmall);
                spin.setIndeterminateTintList(android.content.res.ColorStateList.valueOf(green));
                spin.setContentDescription("正在执行");spin.setVisibility(View.GONE);
                spins.put(name,spin);line.addView(spin,dp(17),dp(17));
            }
            if(current)line.addView(decoration("选中",24,green));
            if(duplicate)line.addView(text("  同名",13,gray,false));
            line.setOnClickListener(v->{
                if(duplicate){info("请先在电脑上区分同名对话");return;}
                dialog.dismiss();if(!current)switchThread(from,name);
            });
            list.addView(line,MATCH,WRAP);
        }
        Runnable repaint=()->{
            JSONObject state=sync.state;
            if(state==null||!from.equals(state.optString("title"))){dialog.dismiss();return;}
            Set<String> active=new HashSet<>();
            JSONArray running=state.optJSONArray("activeRows");
            if(running!=null)for(int i=0;i<running.length();i++)active.add(running.optString(i));
            if(state.optBoolean("running"))active.add(from);
            for(Map.Entry<String,ProgressBar> pair:spins.entrySet())
                pair.getValue().setVisibility(sync.online&&active.contains(pair.getKey())?View.VISIBLE:View.GONE);
        };
        updateRows=repaint;repaint.run();
        dialog.setOnDismissListener(d->{if(updateRows==repaint)updateRows=null;});
        list.addView(empty);
        filter.addTextChangedListener(new TextWatcher(){
            public void beforeTextChanged(CharSequence s,int st,int count,int after){}
            public void onTextChanged(CharSequence s,int st,int before,int count){}
            public void afterTextChanged(Editable e){
                String query=e.toString().trim().toLowerCase(Locale.ROOT);int found=0;
                for(int i=0;i<list.getChildCount()-1;i++){
                    View v=list.getChildAt(i);boolean yes=((String)v.getTag()).contains(query);
                    v.setVisibility(yes?View.VISIBLE:View.GONE);if(yes)found++;
                }
                empty.setVisibility(found==0?View.VISIBLE:View.GONE);scroll.scrollTo(0,0);
            }
        });
        panel.addView(scroll,MATCH,(int)(getResources().getDisplayMetrics().heightPixels*.52f));
        dialog.setContentView(panel);Window w=dialog.getWindow();w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
        w.setGravity(Gravity.BOTTOM);w.setDimAmount(.23f);w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE|WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN);
        dialog.show();w.setLayout(Math.min(getResources().getDisplayMetrics().widthPixels-dp(22),dp(540)),WRAP);
    }
    final Map<String,String> savedTexts=new HashMap<>();
    final Map<String,List<Upload>> savedFiles=new HashMap<>();
    Runnable updateRows;
    void showQuota(){
        TextView body=text("",15,ink,false);pad(body,22,12);
        AlertDialog dialog=new AlertDialog.Builder(this).setTitle("额度与重置时间").setView(body).setPositiveButton("关闭",null).show();
        Runnable tick=new Runnable(){ public void run(){
            if(!dialog.isShowing())return;
            JSONObject q=sync.state==null?null:sync.state.optJSONObject("quota");
            StringBuilder b=new StringBuilder();
            if(!sync.online)b.append("离线 · 上次记录\n\n");
            JSONArray windows=q==null?null:q.optJSONArray("windows");
            if(windows==null||windows.length()==0)b.append("暂无账号额度数据\n");
            else for(int i=0;i<windows.length();i++){
                JSONObject w=windows.optJSONObject(i);if(w==null)continue;
                long m=w.optLong("minutes"),end=w.optLong("reset")*1000L,left=(end-System.currentTimeMillis())/1000;
                String label=m==10080?"每周":m%60==0?m/60+" 小时":m+" 分钟";
                b.append(label+"额度  ");
                if(left<=0)b.append("已到重置时间，等待更新\n");
                else b.append(String.format(Locale.getDefault(),"剩余 %.1f%%\n距重置 %d天 %02d:%02d:%02d\n",w.optDouble("remaining"),left/86400,left/3600%24,left/60%60,left%60));
                b.append(new java.text.SimpleDateFormat("MM-dd HH:mm",Locale.getDefault()).format(new Date(end))+" 本地时间\n\n");
            }
            if(q!=null&&q.has("context"))b.append(String.format(Locale.getDefault(),"当前会话上下文约剩 %,d Token\n",q.optLong("context")));
            if(q!=null)b.append("记录时间 "+q.optString("at","").replace("T"," "));
            body.setText(b.toString());body.postDelayed(this,1000);
        }};
        dialog.setOnDismissListener(d->body.removeCallbacks(tick));tick.run();
    }
    void options(){
        ArrayList<String> labels=new ArrayList<>();ArrayList<Runnable> acts=new ArrayList<>();
        labels.add("额度与重置时间");acts.add(this::showQuota);
        labels.add("切换对话");acts.add(this::threads);
        labels.add("搜索对话");acts.add(()->{
            EditText field=new EditText(this);field.setHint("在同步记录中查找");
            new AlertDialog.Builder(this).setTitle("搜索对话").setView(field).setPositiveButton("查找",(d,i)->chat.search(field.getText().toString())).setNegativeButton("取消",null).show();
        });
        labels.add(sync.paused?"恢复同步":"暂停同步");acts.add(sync::pause);
        labels.add(sync.service==null?"开启后台同步与回复通知":"关闭后台同步");acts.add(this::background);
        if(rich()&&sync.state.optJSONObject("widget")!=null){
            labels.add(followDraft?"暂停双向草稿同步":"恢复双向草稿同步");acts.add(()->{followDraft=!followDraft;entry.removeCallbacks(pushDraft);draft(sync.state);controls();});
            labels.add("权限 · "+sync.state.optJSONObject("widget").optString("mode","查看"));acts.add(this::permissions);
            labels.add("补全历史记录");acts.add(()->sync.action("history",obj(),r->info("已请求主机补全历史")));
        }
        labels.add("断开并清除本机记录");acts.add(()->confirm("断开配对？","此设备将清除配对信息和对话缓存。主机仍会运行。",sync::disconnect));
        choose("Codex Anywhere",labels,acts);
    }
    void background(){
        if(sync.service!=null){stopService(new Intent(this,SyncService.class));return;}
        if(Build.VERSION.SDK_INT>=33&&checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)!=PackageManager.PERMISSION_GRANTED){
            requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS},16);return;
        }
        try{startForegroundService(new Intent(this,SyncService.class));info("后台同步已开启，可在通知中停止");}
        catch(Exception e){info("系统限制后台同步，请在前台使用");}
    }
    void choose(String name,List<String> labels,List<Runnable> acts){
        if(labels.isEmpty()){info("主机暂未提供可用选项");return;}
        getSystemService(InputMethodManager.class).hideSoftInputFromWindow(entry.getWindowToken(),0);
        if(isFinishing()||isDestroyed()||sync.ui!=this)return;
        Dialog dialog=new Dialog(this,android.R.style.Theme_Material_Light_Dialog_NoActionBar);
        LinearLayout panel=stack(false);panel.setBackground(bg(white,23,0));pad(panel,12,12);
        LinearLayout top=stack(true);TextView heading=text(name,18,ink,true);pad(heading,10,8);flex(top,heading);
        top.addView(icon("关闭",40,gray,pale,dialog::dismiss));panel.addView(top);gap(panel,9);
        ScrollView scroll=new ScrollView(this);LinearLayout choices=stack(false);scroll.addView(choices);
        for(int i=0;i<labels.size();i++){
            String label=labels.get(i);final int index=i;
            boolean selected=label.startsWith("✓")||label.startsWith("●");
            boolean level=label.startsWith("○")||label.startsWith("●");
            boolean speed=label.startsWith("⚡");
            if(speed||label.contains("推理强度  1 ")||label.startsWith("断开并")){gap(choices,4);rule(choices);gap(choices,4);}
            LinearLayout row=stack(true);row.setMinimumHeight(dp(49));pad(row,12,8);
            row.setBackground(new RippleDrawable(android.content.res.ColorStateList.valueOf(0x14000000),bg(selected?0xffedf8f5:white,14,0),null));
            String display=(selected||level||speed)?label.substring(1).trim():label;
            int tint=selected?green:label.startsWith("断开并")?0xffb93930:ink;
            if(level||speed){
                row.addView(decoration(speed?"闪电":selected?"选中":"未选中",23,speed?ink:selected?green:gray));gap(row,10);
            }
            TextView item=text(display,16,tint,selected);item.setMaxLines(4);item.setEllipsize(TextUtils.TruncateAt.END);flex(row,item);
            if(selected&&!level)row.addView(decoration("选中",24,green));
            if(label.startsWith("权限 ·")||label.startsWith("搜索对话"))row.addView(decoration("展开",22,gray));
            row.setSelected(selected);row.setOnClickListener(v->{dialog.dismiss();acts.get(index).run();});
            choices.addView(row,-1,-2);
        }
        panel.addView(scroll,-1,Math.min(dp(51)*labels.size()+dp(14),(int)(getResources().getDisplayMetrics().heightPixels*.60f)));
        dialog.setContentView(panel);Window window=dialog.getWindow();
        window.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));window.setGravity(Gravity.BOTTOM);window.setDimAmount(.23f);
        dialog.show();window.setLayout(Math.min(getResources().getDisplayMetrics().widthPixels-dp(22),dp(540)),WRAP);
        WindowManager.LayoutParams params=window.getAttributes();params.y=dp(12);window.setAttributes(params);
    }
    void confirm(String label,String detail,Runnable task){
        new AlertDialog.Builder(this).setTitle(label).setMessage(detail).setNegativeButton("取消",null)
            .setPositiveButton("确认",(d,i)->task.run()).show();
    }
    boolean rich(){return sync.state!=null&&sync.state.optBoolean("extended");}
    void models(){
        if(!rich()){info("请使用新版 Windows 助手的 Android 手机共享");return;}
        sync.action("models",obj(),r->{
            JSONObject o=r.optJSONObject("result");if(o==null)return;
            ArrayList<String> labels=new ArrayList<>();ArrayList<Runnable> acts=new ArrayList<>();
            JSONArray rows=o.optJSONArray("rows");
            if(rows!=null)for(int i=0;i<rows.length();i++){
                JSONArray a=rows.optJSONArray(i);if(a==null||!a.optBoolean(2))continue;
                String name=a.optString(0);labels.add((a.optBoolean(1)?"✓  ":"")+name);acts.add(()->command("model",name));
            }
            if(!o.isNull("fast")){
                labels.add("⚡ 快速模式    "+(o.optBoolean("fast")?"开":"关"));
                acts.add(()->command("fast",!o.optBoolean("fast")));
            }
            JSONArray levels=o.optJSONArray("level");
            if(levels!=null)for(int j=1;j<=levels.optInt(1)&&j<=8;j++){
                final int level=j;
                labels.add((levels.optInt(0)==j?"●  ":"○  ")+"推理强度  "+j+" / "+levels.optInt(1));
                acts.add(()->command("level",level));
            }
            choose("模型与推理",labels,acts);
        });
    }
    void permissions(){
        sync.action("modes",obj(),r->{
            JSONArray rows=r.optJSONArray("result");
            ArrayList<String> labels=new ArrayList<>();ArrayList<Runnable> acts=new ArrayList<>();
            if(rows!=null)for(int i=0;i<rows.length();i++){
                JSONArray row=rows.optJSONArray(i);if(row==null)continue;
                if(!row.optBoolean(1))continue;
                String mode=row.optString(0);
                labels.add(mode);acts.add(()->confirm("更改主机审批模式？",mode,()->command("mode",mode)));
            }
            choose("主机权限",labels,acts);
        });
    }
    void command(String op,Object value){sync.action(op,obj("value",value),r->{});}
    void shortcut(String id,String title){
        if(!sync.online||sync.busy){info("请等待主机连接完成");return;}
        sync.action("tool",obj("value",obj("shortcut",id)),r->{
            if("draw".equals(id)){info("已在电脑打开绘图");return;}
            entry.requestFocus();
            entry.post(()->getSystemService(InputMethodManager.class).showSoftInput(entry,InputMethodManager.SHOW_IMPLICIT));
            info("已选择"+title+"，请输入内容");
        });
    }
    void add(){
        if(pendingSubmit!=null){info("已等待发送，请勿重复点击");return;}
        if(readingAttachment){info("请等待附件读取完成");return;}
        getSystemService(InputMethodManager.class).hideSoftInputFromWindow(entry.getWindowToken(),0);
        if(!rich()){info("图片和工具需要新版主机的 Android 手机共享");return;}
        Dialog dialog=new Dialog(this,android.R.style.Theme_Material_Light_Dialog_NoActionBar);
        LinearLayout panel=stack(false);panel.setBackground(bg(white,24,0));pad(panel,11,12);
        LinearLayout top=stack(true);TextView heading=text("添加",18,ink,true);pad(heading,12,7);flex(top,heading);
        top.addView(icon("关闭",40,gray,pale,dialog::dismiss));panel.addView(top);gap(panel,6);
        ScrollView scroll=new ScrollView(this);LinearLayout rows=stack(false);scroll.addView(rows);
        String[] names={"图片和截图","文件","目标","计划","绘图","主机工具与插件"};
        String[] hints={"可多选，最多 6 张","","设置要持续追求的目标","使用“计划”技能","绘制草图",""};
        Runnable[] jobs={
            ()->startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("image/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE,true),12),
            ()->startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"),14),
            ()->shortcut("goal","目标"),()->shortcut("plan","计划"),
            ()->Sketch.open(this),
            this::plugins
        };
        for(int i=0;i<names.length;i++){
            if(i==2||i==5){gap(rows,4);rule(rows);gap(rows,4);}
            LinearLayout row=stack(true);pad(row,8,9);row.setMinimumHeight(dp(51));
            row.setBackground(new RippleDrawable(android.content.res.ColorStateList.valueOf(0x14000000),bg(white,14,0),null));
            Glyph g=new Glyph(this,names[i],i==4?green:0xff53595e);g.setContentDescription(null);
            row.addView(g,dp(30),dp(30));gap(row,9);
            row.addView(text(names[i],16,ink,false));gap(row,10);
            if(!hints[i].isEmpty())flex(row,text(hints[i],14,gray,false));
            if(i==5){flex(row,new Space(this));row.addView(text("›",22,gray,false));}
            final Runnable job=jobs[i];row.setOnClickListener(v->{dialog.dismiss();job.run();});rows.addView(row,MATCH,WRAP);
        }
        panel.addView(scroll,MATCH,Math.min(dp(328),(int)(getResources().getDisplayMetrics().heightPixels*.68f)));
        dialog.setContentView(panel);Window window=dialog.getWindow();
        window.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));window.setGravity(Gravity.BOTTOM);window.setDimAmount(.23f);
        dialog.show();window.setLayout(Math.min(getResources().getDisplayMetrics().widthPixels-dp(22),dp(540)),WRAP);
        WindowManager.LayoutParams params=window.getAttributes();params.y=dp(12);window.setAttributes(params);
    }
    void plugins(){
        sync.action("tools",obj(),r->{
            JSONArray rows=r.optJSONArray("result");ArrayList<String> names=new ArrayList<>();ArrayList<Runnable> picks=new ArrayList<>();
            if(rows!=null)for(int i=0;i<rows.length();i++){
                JSONObject row=rows.optJSONObject(i);if(row==null||!row.optBoolean("enabled"))continue;
                String label=row.optString("title");
                if(label.startsWith("绘图 ")||label.startsWith("Draw ")){
                    names.add("在电脑上绘图");picks.add(()->shortcut("draw","绘图"));continue;
                }
                names.add(label);picks.add(()->command("tool",row));
            }
            choose("主机工具与插件",names,picks);
        });
    }
    void controls(){
        if(queued&&attachment!=queuedFile)cancelQueue();updateComposer();
        extras.removeAllViews();
        if(attachment==null)lastStrip=null;
        if(attachment!=null){
            HorizontalScrollView strip=new HorizontalScrollView(this);strip.setHorizontalScrollBarEnabled(false);
            strip.setBackground(bg(white,12,0));strip.setPadding(0,dp(5),0,0);
            LinearLayout row=stack(true);strip.addView(row);
            for(int i=0;i<attachment.size();i++){
                final int at=i;Upload item=attachment.get(i);
                FrameLayout tile=new FrameLayout(this);
                if(item.preview!=null){
                    ImageView preview=new ImageView(this);preview.setImageBitmap(item.preview);
                    preview.setScaleType(ImageView.ScaleType.CENTER_CROP);preview.setClipToOutline(true);
                    preview.setContentDescription("附件预览 "+(i+1)+" / "+attachment.size());
                    preview.setBackground(bg(pale,12,0));preview.setForeground(bg(Color.TRANSPARENT,12,line));
                    preview.setOnClickListener(v->Gallery.attachment(this,at));
                    FrameLayout.LayoutParams lp=new FrameLayout.LayoutParams(dp(68),dp(68));lp.topMargin=dp(7);lp.rightMargin=dp(8);
                    tile.addView(preview,lp);
                }else{
                    TextView file=text(item.name,14,ink,false);file.setMaxLines(2);pad(file,12,10);
                    file.setEllipsize(TextUtils.TruncateAt.MIDDLE);file.setBackground(bg(pale,12,0));file.setMaxWidth(dp(210));file.setPadding(dp(12),dp(10),dp(36),dp(10));
                    tile.addView(file);
                }
                tile.setMinimumWidth(dp(76));
                View remove=icon("关闭",28,white,0xe61b1d20,()->{
                    ArrayList<Upload> next=new ArrayList<>(attachment);next.remove(item);
                    attachment=next.isEmpty()?null:next;controls();
                });
                remove.setContentDescription(attachment.size()==1?"移除附件":"移除附件 "+(i+1));
                FrameLayout.LayoutParams rp=new FrameLayout.LayoutParams(dp(28),dp(28),Gravity.TOP|Gravity.END);
                tile.addView(remove,rp);
                row.addView(tile);gap(row,7);
            }
            extras.addView(strip,MATCH,WRAP);gap(extras,6);
            if(attachment!=lastStrip){stripOffset=Integer.MAX_VALUE;lastStrip=attachment;}
            strip.setOnScrollChangeListener((View v,int x,int y,int oldX,int oldY)->stripOffset=x);
            strip.post(()->{if(strip.isAttachedToWindow())strip.scrollTo(Math.min(row.getWidth(),stripOffset),0);});
        }
        if(displayed==null)return;
        if(conflict){
            LinearLayout choices=stack(true);
            choices.addView(pill("使用电脑草稿",ink,pale,()->{acceptDraft(Draft.key(displayed.optString("draft")));controls();}));
            gap(choices,6);
            choices.addView(pill("保留手机草稿",green,pale,()->{
                baseline=Draft.key(displayed.optString("draft"));conflict=false;controls();if(followDraft)entry.post(pushDraft);
            }));
            extras.addView(choices);
        }
        JSONObject widget=displayed.optJSONObject("widget");
        if(widget!=null){
            String goal=Chat.str(widget,"goal");
            String chip=Chat.str(widget,"chip");
            entry.setHint(Chat.str(widget,"hint").isEmpty()?"和 Codex 一起工作":widget.optString("hint"));
            if(!chip.isEmpty())extras.addView(pill("取消目标    ×",green,pale,()->command("goal","chip")));
            if(!goal.isEmpty()){
                TextView t=pill("◎  "+goal,green,0xffeaf7f3,()->{
                    ArrayList<String> labels=new ArrayList<>();ArrayList<Runnable> acts=new ArrayList<>();
                    for(String k:new String[]{"toggle","edit","clear"})if(!Chat.str(widget,k).isEmpty()){
                        labels.add(widget.optString(k));acts.add(()->confirm("操作当前目标？",widget.optString(k),()->command("goal",k)));
                    }
                    choose("当前目标",labels,acts);
                });t.setMaxLines(2);t.setEllipsize(TextUtils.TruncateAt.END);extras.addView(t,MATCH,WRAP);
            }
        }
        JSONObject q=displayed.optJSONObject("question");
        if(q!=null){
            LinearLayout card=stack(true);pad(card,10,10);
            card.setBackground(bg(0xfff1f8f6,16,0xffcbe6dd));
            card.addView(decoration("问题",28,green));gap(card,8);
            LinearLayout labels=stack(false);
            labels.addView(text("待回答",12,green,true));gap(labels,3);
            TextView question=text(Chat.str(q,"prompt"),15,ink,true);
            question.setMaxLines(2);question.setEllipsize(TextUtils.TruncateAt.END);labels.addView(question);
            flex(card,labels);gap(card,6);card.addView(decoration("展开",23,green));
            card.setContentDescription("查看问题");card.setOnClickListener(v->{if(sheet==null)new QuestionSheet(this);});
            extras.addView(card,MATCH,WRAP);

        }
    }
    protected void onActivityResult(int req,int code,Intent result){
        super.onActivityResult(req,code,result);
        if(code!=RESULT_OK||result==null)return;
        if(req==11){pair(result.getStringExtra("url"));return;}
        Uri uri=result.getData();if(!connected)return;
        if(req==13&&download!=null&&uri!=null&&"content".equals(uri.getScheme())){JSONObject file=download;download=null;if(sync.link==downloadLink)chat.save(file,uri);downloadLink=null;return;}
        if(req!=12&&req!=14)return;
        LinkedHashSet<Uri> picks=new LinkedHashSet<>();
        if(uri!=null)picks.add(uri);
        ClipData clip=result.getClipData();
        if(clip!=null)for(int i=0;i<clip.getItemCount();i++)picks.add(clip.getItemAt(i).getUri());
        if(picks.isEmpty()||picks.contains(null))return;
        if(picks.size()+(attachment==null?0:attachment.size())>6){info("一次最多添加 6 张图片");return;}
        String uploadTitle=sync.state.optString("title");Link original=sync.link;readingAttachment=true;updateComposer();
        sync.io.execute(()->{
            try{
                ArrayList<Upload> additions=new ArrayList<>();int total=0;
                for(Uri pick:picks){
                    if(!"content".equals(pick.getScheme()))throw new IOException();
                    Upload item=readItem(pick,req);total+=item.bytes;
                    if(total>12*1024*1024){runOnUiThread(()->info("图片合计不能超过 12 MB"));return;}
                    additions.add(item);
                }
                runOnUiThread(()->{if(sync.link==original&&!isDestroyed()){if(sync.state!=null&&uploadTitle.equals(sync.state.optString("title")))appendUploads(additions);else info("对话已变化，请重新选择附件");}});
            }catch(Exception e){runOnUiThread(()->info("读取失败，请选择支持的文件，每个不超过 8 MB"));}
            finally{runOnUiThread(()->{if(sync.link==original){readingAttachment=false;updateComposer();}});}
        });
    }
    Upload readItem(Uri uri,int req)throws IOException{
            try(InputStream in=getContentResolver().openInputStream(uri)){
                String name=req==12?"手机图片":"手机文件";
                try(android.database.Cursor c=getContentResolver().query(uri,new String[]{"_display_name"},null,null,null)){
                    if(c!=null&&c.moveToFirst()&&!c.isNull(0))name=c.getString(0);
                }
                ByteArrayOutputStream out=new ByteArrayOutputStream();byte[] buf=new byte[16384];int n;
                while((n=in.read(buf))!=-1){
                    if(out.size()+n>8*1024*1024)throw new IOException("附件不能超过 8 MB");
                    out.write(buf,0,n);
                }
                if(out.size()==0)throw new IOException("文件为空");
                String mime=getContentResolver().getType(uri);
                if(name.lastIndexOf('.')<1&&mime!=null){
                    String ext=android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(mime);
                    if(ext!=null)name+="."+ext;
                }
                if(!name.toLowerCase(Locale.ROOT).matches(".*[.](jpg|jpeg|png|webp|gif|bmp|pdf|txt|md|csv|json|docx|xlsx|pptx|zip|rs|java|kt|xml)")){
                    throw new IOException("不支持此文件类型");
                }
                byte[] bytes=out.toByteArray();
                Bitmap thumb=Chat.decode(bytes,384);
                String data=android.util.Base64.encodeToString(bytes,android.util.Base64.NO_WRAP);
                if(req==12&&thumb==null)throw new IOException();
                return new Upload(name,data,thumb,bytes.length);
            }
    }
}
