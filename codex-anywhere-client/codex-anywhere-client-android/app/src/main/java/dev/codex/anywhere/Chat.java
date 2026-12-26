package dev.codex.anywhere;

import android.app.*;
import android.content.*;
import android.graphics.*;
import android.net.Uri;
import android.text.*;
import android.text.style.*;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.*;
import java.util.regex.*;
import org.json.*;
import static dev.codex.anywhere.Link.obj;

final class Chat {
    final MainActivity a;
    final List<View> blocks=new ArrayList<>();
    final List<String> cache=new ArrayList<>();
    final Map<ImageView,JSONObject> waiting=new WeakHashMap<>();
    final Set<String> loading=new HashSet<>();
    final List<String> searchable=new ArrayList<>();
    Chat(MainActivity owner){a=owner;}
    int d(float x){return a.dp(x);}
    void show(JSONObject state){
        JSONArray turns=state.optJSONArray("turns");if(turns==null)return;
        LinearLayout box=a.messages;
        if(box.getChildCount()==0||blocks.isEmpty()||box.getChildAt(0)!=blocks.get(0)){
            box.removeAllViews();blocks.clear();cache.clear();searchable.clear();
        }
        int common=0;
        while(common<turns.length()&&common<cache.size()&&cache.get(common).equals(turns.optString(common)))common++;
        // A previously last turn loses its live change buttons on append.
        if(common>0&&common==blocks.size()&&common<turns.length()&&turns.optJSONObject(common-1)!=null
                &&turns.optJSONObject(common-1).optJSONObject("changes")!=null)common--;
        while(blocks.size()>common){
            box.removeViewAt(common);blocks.remove(common);cache.remove(common);searchable.remove(common);
        }
        for(int i=common;i<turns.length();i++){
            JSONObject t=turns.optJSONObject(i);if(t==null)continue;
            LinearLayout block=a.stack(false);
            String q=str(t,"q"),answer=str(t,"a");
            media(block,t.optJSONArray("photos"),true);
            if(!q.isEmpty()){
                a.gap(block,9);
                TextView user=a.text(q,16,a.ink,false);user.setTextIsSelectable(true);a.pad(user,15,10);
                user.setMaxWidth(Math.min(d(590),(int)(a.getResources().getDisplayMetrics().widthPixels*.79)));
                user.setBackground(a.bg(a.pale,20,0));
                LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-2,-2);lp.gravity=Gravity.END;block.addView(user,lp);a.gap(block,16);
            }
            new Transcript(this,block,t,i).render(answer);
            JSONArray files=t.optJSONArray("downloads");
            if(files!=null)for(int j=0;j<files.length();j++){
                JSONObject file=files.optJSONObject(j);if(file==null)continue;
                LinearLayout fileLine=a.stack(true);fileLine.addView(a.decoration("下载",23,0xff1762af));a.gap(fileLine,5);
                TextView link=a.text(file.optString("name"),15,0xff1762af,false);
                link.setPaintFlags(link.getPaintFlags()|Paint.UNDERLINE_TEXT_FLAG);a.pad(link,0,11);a.flex(fileLine,link);
                fileLine.setOnClickListener(v->saveAs(file));block.addView(fileLine,-1,-2);
            }
            changes(block,t.optJSONObject("changes"),i==turns.length()-1);
            if(!answer.isEmpty()){
                a.gap(block,4);block.addView(a.copyButton("复制回复",40,answer));
            }
            a.gap(block,10);box.addView(block,-1,-2);blocks.add(block);cache.add(t.toString());searchable.add(q+"\n"+answer+"\n"+str(t,"details"));
        }
        box.post(this::loadVisible);
        if(turns.length()==0&&box.getChildCount()==0)box.addView(a.text("已连接，等待新消息",15,a.gray,false));
    }
    static String str(JSONObject t,String k){return t.isNull(k)?"":t.optString(k);}
    void search(String query){
        String term=query.trim().toLowerCase(Locale.ROOT);if(term.isEmpty())return;
        ArrayList<String> labels=new ArrayList<>();ArrayList<Runnable> actions=new ArrayList<>();
        for(int i=searchable.size()-1;i>=0;i--){
            String s=searchable.get(i);int pos=s.toLowerCase(Locale.ROOT).indexOf(term);
            if(pos<0)continue;
            View block=blocks.get(i);
            labels.add(s.substring(Math.max(0,pos-12),Math.min(s.length(),pos+35)).replace('\n',' '));
            actions.add(()->a.scroller.smoothScrollTo(0,block.getTop()));
        }
        if(labels.isEmpty())a.info("没有匹配的消息");else a.choose("搜索结果",labels,actions);
    }
    boolean contains(JSONArray list,String name){
        if(list!=null)for(int i=0;i<list.length();i++)if(name.equals(list.optString(i)))return true;return false;
    }
    void body(LinearLayout p,String[] lines,JSONObject turn){
        for(int i=0;i<lines.length;i++){
            String s=lines[i];if(s.trim().isEmpty()){a.gap(p,6);continue;}
            if(s.startsWith("~~~")||s.startsWith("```")){
                StringBuilder code=new StringBuilder();
                while(++i<lines.length&&!lines[i].startsWith(s.substring(0,3)))code.append(lines[i]).append("\n");
                if(code.length()>0)code.setLength(code.length()-1);
                code(p,code.toString(),s.substring(3).trim());continue;
            }
            boolean md=TableRows.starts(lines,i);
            if(s.contains("\t")||md){
                ArrayList<String[]> data=new ArrayList<>();
                while(i<lines.length){
                    String row=lines[i];
                    if(md?(row.indexOf('|')<0||row.contains("\t")||TableRows.split(row).length<2):!row.contains("\t"))break;
                    String[] cells=md?TableRows.split(row):row.split("\t",-1);
                    if(!md||!TableRows.divider(cells))data.add(cells);
                    i++;
                }
                i--;if(!data.isEmpty())tableView(p,data,md||contains(turn.optJSONArray("headers"),data.get(0)[0]));continue;
            }
            boolean heading=contains(turn.optJSONArray("headings"),s)||s.matches("^#{1,4} .*|^[一二三四五六七八九十]+、.{1,26}");
            boolean muted=s.matches("^(已运行|已编辑|正在处理|已查看|已思考|正在思考|已执行|用时 |已读取).*");
            TextView tv=a.text("",heading?18:muted?14:16,muted?a.gray:a.ink,heading);
            String plain=s.replaceFirst("^#{1,4} +","").replaceFirst("^- ","•  ");
            tv.setText(formatted(plain));tv.setTextIsSelectable(true);tv.setLineSpacing(d(4),1.06f);
            tv.setPadding(0,d(heading?12:4),0,d(heading?6:4));p.addView(tv,-1,-2);
        }
    }
    CharSequence formatted(String plain){
            SpannableStringBuilder sb=new SpannableStringBuilder();
            Matcher m=Pattern.compile("\\*\\*(.+?)\\*\\*|`([^`]+)`").matcher(plain);int start=0;
            while(m.find()){
                sb.append(plain,start,m.start());int left=sb.length();boolean strong=m.group(1)!=null;
                sb.append(m.group(strong?1:2));sb.setSpan(strong?new StyleSpan(Typeface.BOLD):new TypefaceSpan("monospace"),left,sb.length(),33);
                if(!strong)sb.setSpan(new BackgroundColorSpan(a.pale),left,sb.length(),33);
                start=m.end();
            }
            sb.append(plain.substring(start));return sb;
    }
    void tableView(LinearLayout p,List<String[]> rows,boolean header){
        int count=1;for(String[] cells:rows)count=Math.max(count,cells.length);
        if(count>32){for(String[] cells:rows)p.addView(a.text(TextUtils.join("  ",cells),14,a.ink,false));return;}
        HorizontalScrollView scroll=new HorizontalScrollView(a);scroll.setFillViewport(true);
        int stroke=Math.max(1,d(.6f));
        LinearLayout grid=a.stack(false);grid.setBackgroundColor(0xffdce0e4);grid.setPadding(stroke,stroke,stroke,0);
        scroll.addView(grid,-2,-2);
        for(int i=0;i<rows.size();i++){
            LinearLayout row=a.stack(true);row.setBaselineAligned(false);grid.addView(row,-1,-2);
            for(int j=0;j<count;j++){
                String value=j<rows.get(i).length?rows.get(i)[j].trim():"";
                TextView cell=a.text(value,14,a.ink,header&&i==0);cell.setText(formatted(value));if(header&&i==0)cell.setTypeface(Typeface.DEFAULT_BOLD);cell.setTextIsSelectable(true);cell.setBreakStrategy(0);cell.setGravity(Gravity.CENTER_VERTICAL);
                cell.setBackgroundColor(header&&i==0?a.pale:a.white);a.pad(cell,10,10);
                int available=Math.min(a.getResources().getDisplayMetrics().widthPixels,d(800))-d(34)-(count+1)*stroke;
                int first=available*56/100;
                LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(count==2?(j==0?first:available-first):Math.max(d(125),available/count),-1,0);
                lp.bottomMargin=stroke;lp.rightMargin=j+1==count?0:stroke;row.addView(cell,lp);
            }
        }
        a.gap(p,8);p.addView(scroll,-1,-2);a.gap(p,12);
    }
    void activity(LinearLayout p,String icon,String caption){
        LinearLayout line=a.stack(true);a.pad(line,0,9);
        line.addView(a.decoration(icon,23,a.gray));a.gap(line,7);
        a.flex(line,a.text(caption,14,a.gray,false));p.addView(line,-1,-2);
    }
    void code(LinearLayout parent,String source,String language){
        LinearLayout box=a.stack(false);box.setBackground(a.bg(0xfff6f7f8,14,a.line));
        LinearLayout bar=a.stack(true);a.pad(bar,12,2);
        a.flex(bar,a.text(language.isEmpty()?"代码":language,13,a.gray,true));
        bar.addView(a.copyButton("复制",38,source));
        box.addView(bar);a.rule(box);
        TextView text=a.text(source,14,a.ink,false);text.setTypeface(Typeface.MONOSPACE);text.setLineSpacing(d(4),1);
        text.setTextIsSelectable(true);text.setBreakStrategy(0);a.pad(text,13,12);
        box.addView(text,-1,-2);a.gap(parent,6);parent.addView(box,-1,-2);a.gap(parent,6);
    }
    final Map<String,Long> requested=new HashMap<>();
    void commandGroup(LinearLayout parent,JSONArray group,int turn,int index,String key){
        String caption=group.optString(0,"已运行命令");JSONArray items=group.optJSONArray(1);
        int n=items==null?0:items.length(),expected=Transcript.count(caption);
        boolean incomplete=n==0||n<expected||caption.startsWith("正在")||caption.startsWith("Running ");
        LinearLayout header=a.stack(true);header.setMinimumHeight(d(44));
        header.addView(a.decoration("命令",23,a.gray));a.gap(header,7);
        TextView label=a.text(caption,14,a.gray,false);header.addView(label);
        Glyph arrow=a.decoration("展开",22,a.gray);header.addView(arrow);parent.addView(header,-1,-2);
        LinearLayout list=a.stack(false);list.setPadding(d(14),0,0,d(6));parent.addView(list,-1,-2);
        for(int j=0;j<n;j++){
            String raw=items.optString(j).replace("\r\n","\n").replace('\r','\n');
            final int ordinal=j+1;
            String child=key+":"+j+":"+raw.hashCode();
            LinearLayout box=a.stack(false);box.setBackground(a.bg(0xfff7f8f9,12,0));
            LinearLayout line=a.stack(true);line.setMinimumHeight(d(44));a.pad(line,9,2);
            TextView cmd=a.text(raw.replace('\n',' '),13,0xff49525d,false);
            cmd.setTypeface(Typeface.MONOSPACE);cmd.setMaxLines(1);cmd.setEllipsize(TextUtils.TruncateAt.END);
            a.flex(line,cmd);
            Glyph marker=a.decoration("展开",22,a.gray);line.addView(marker);box.addView(line,-1,-2);
            Runnable draw=()->{
                boolean full=a.opened.contains(child);
                marker.setName(full?"收起":"展开");
                cmd.setText(full?"命令 "+ordinal:raw.replace('\n',' '));
                if(box.getChildCount()>1)box.removeViews(1,box.getChildCount()-1);
                if(full){
                    a.rule(box);
                    TextView entire=a.text(raw,14,a.ink,false);entire.setTypeface(Typeface.MONOSPACE);
                    entire.setTextIsSelectable(true);entire.setBreakStrategy(0);entire.setLineSpacing(d(4),1);
                    a.pad(entire,12,10);box.addView(entire,-1,-2);
                    View copy=a.copyButton("复制命令",0,raw);
                    LinearLayout.LayoutParams end=new LinearLayout.LayoutParams(-2,-2);end.gravity=Gravity.END;box.addView(copy,end);
                }
            };
            line.setOnClickListener(v->{if(!a.opened.add(child))a.opened.remove(child);draw.run();});
            draw.run();list.addView(box,-1,-2);a.gap(list,6);
        }
        TextView refresh=a.text("",13,a.gray,false);a.pad(refresh,8,10);
        if(incomplete)list.addView(refresh,-1,-2);
        Runnable hint=()->{
            long age=android.os.SystemClock.elapsedRealtime()-requested.getOrDefault(key,-10000L);
            if(age<3000){
                refresh.setText("正在读取命令详情…");
            }else{
                refresh.setText(n==0?"未读取到详情，请让 Codex 显示原消息后点此重试":(expected>n?"已同步 "+n+" / "+expected+" 条":"命令执行中")+" · 刷新");
            }
        };
        Runnable load=()->{
            if(!header.isAttachedToWindow()||!a.opened.contains(key))return;
            if(!a.rich()||!a.sync.online||a.sync.busy){
                a.info("请等待主机连接后重试");return;
            }
            long now=android.os.SystemClock.elapsedRealtime();
            if(now-requested.getOrDefault(key,-10000L)<3000)return;
            requested.put(key,now);hint.run();refresh.postDelayed(hint,3100);
            JSONObject args=obj("number",turn,"label",caption,"group",index<0?null:index,"summary",index<0);
            a.sync.action("commands",args,r->{});
        };
        refresh.setOnClickListener(v->load.run());
        Runnable update=()->{
            boolean expanded=a.opened.contains(key);list.setVisibility(expanded?View.VISIBLE:View.GONE);
            arrow.setName(expanded?"收起":"展开");header.setContentDescription(caption+(expanded?"，已展开":"，已折叠"));
            if(expanded&&incomplete){hint.run();refresh.postDelayed(hint,3100);}
        };
        header.setOnClickListener(v->{if(!a.opened.add(key))a.opened.remove(key);else if(incomplete)load.run();update.run();});
        update.run();
    }
    void changes(LinearLayout block,JSONObject c,boolean last){
        if(c==null||c.optJSONArray("files")==null)return;
        LinearLayout box=a.stack(false);box.setBackground(a.bg(a.white,14,a.line));a.pad(box,12,11);
        LinearLayout head=a.stack(true);head.addView(a.decoration("文件",23,a.gray));a.gap(head,6);
        a.flex(head,a.text(c.optString("title","文件变更"),15,a.ink,true));
        head.addView(a.text(str(c,"added"),14,a.green,true));a.gap(head,8);head.addView(a.text(str(c,"removed"),14,0xffc53634,true));
        box.addView(head,-1,-2);a.gap(box,8);a.rule(box);
        JSONArray files=c.optJSONArray("files");
        for(int j=0;j<files.length();j++){
            JSONArray f=files.optJSONArray(j);if(f==null)continue;
            LinearLayout row=a.stack(true);a.pad(row,0,7);TextView path=a.text(f.optString(0),13,a.gray,false);path.setTextIsSelectable(true);a.flex(row,path);
            row.addView(a.text("  "+f.optString(1),13,a.green,false));row.addView(a.text("  "+f.optString(2),13,0xffcd3937,false));box.addView(row);
        }
        if(last&&a.rich()){
            LinearLayout controls=a.stack(true);
            if(c.optBoolean("view"))controls.addView(a.pill("主机查看更改",a.ink,a.pale,()->a.command("changes","view")));
            if(c.optBoolean("undo")){a.gap(controls,6);controls.addView(a.pill("撤销",0xffb83232,a.pale,()->a.confirm("撤销文件更改？",c.optString("title"),()->a.sync.action("changes",obj("value","undo","expected",c),r->{}))));}
            if(controls.getChildCount()>0){a.rule(box);a.gap(box,8);box.addView(controls);}
        }
        block.addView(box,-1,-2);
    }


    void media(LinearLayout block,JSONArray files,boolean user){
        if(files==null||files.length()==0)return;
        HorizontalScrollView sc=new HorizontalScrollView(a);sc.setHorizontalScrollBarEnabled(false);
        LinearLayout row=a.stack(true);sc.addView(row);
        sc.setOnScrollChangeListener((v,x,y,oldX,oldY)->loadVisible());
        int width=Math.min(d(800),a.getResources().getDisplayMetrics().widthPixels)-d(36);
        for(int i=0;i<files.length();i++){
            JSONObject f=files.optJSONObject(i);if(f==null)continue;
            if(i>0)a.gap(row,9);
            FrameLayout tile=new FrameLayout(a);
            tile.setBackground(a.bg(0xfff5f6f7,15,a.line));tile.setClipToOutline(true);
            int w=files.length()==1?Math.min(width,d(user?194:306)):Math.min(d(210),(width-d(10))/2);
            row.addView(tile,w,Math.round(w*(user?.68f:.73f)));
            ImageView photo=new ImageView(a);photo.setScaleType(ImageView.ScaleType.FIT_CENTER);
            photo.setContentDescription(f.optString("name","图片"));tile.addView(photo,-1,-1);
            TextView caption=a.text("加载中…",13,a.gray,false);caption.setGravity(Gravity.CENTER);
            tile.addView(caption,-1,-1);photo.setTag(caption);waiting.put(photo,f);
            final int at=i;
            photo.setOnClickListener(v->new Gallery(a,files,at,null));
        }
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-2,-2);lp.gravity=user?Gravity.END:Gravity.START;
        block.addView(sc,lp);a.gap(block,8);
    }
    void display(ImageView view,Bitmap bitmap){
        TextView notice=(TextView)view.getTag();
        if(bitmap!=null){
            view.setImageBitmap(bitmap);
            if(notice!=null)notice.setVisibility(View.GONE);
        }else{
            view.setImageResource(android.R.color.transparent);
            if(notice!=null){notice.setText("轻触重新加载");notice.setVisibility(View.VISIBLE);}
        }
    }
    void loadVisible(){
        if(!a.connected||a.sync.ui!=a||!a.sync.online||a.isDestroyed()||a.chat!=this)return;
        Rect bounds=new Rect();
        for(Map.Entry<ImageView,JSONObject> item:waiting.entrySet()){
            ImageView photo=item.getKey();
            if(photo==null||!photo.isAttachedToWindow())continue;
            if(!photo.getGlobalVisibleRect(bounds)){photo.setImageDrawable(null);continue;}
            JSONObject file=item.getValue();
            String id=file.optString("id");
            Bitmap cached=a.images.get(id);
            if(cached!=null){if(photo.getDrawable()==null||photo.getDrawable() instanceof android.graphics.drawable.ColorDrawable)display(photo,cached);continue;}
            if(photo.getDrawable()!=null||loading.size()>=3||!loading.add(id))continue;
            Link link=a.sync.link;
            a.sync.thumbnails.execute(()->{
                Bitmap decoded=null;
                try{if(link==a.sync.link)decoded=decode(link.media(id),900);}catch(Exception ignored){}
                final Bitmap result=decoded;
                a.runOnUiThread(()->{
                    if(link!=a.sync.link||a.isDestroyed()||a.chat!=this)return;
                    loading.remove(id);
                    if(result!=null)a.images.put(id,result);
                    if(photo.isAttachedToWindow())display(photo,result);
                    loadVisible();
                });
            });
        }
    }
    static Bitmap decode(byte[] b,int max){
        BitmapFactory.Options o=new BitmapFactory.Options();o.inJustDecodeBounds=true;
        BitmapFactory.decodeByteArray(b,0,b.length,o);
        if(o.outWidth<=0||o.outHeight<=0)return null;
        o.inSampleSize=1;
        while(Math.max(o.outWidth,o.outHeight)/o.inSampleSize>max ||
          (long)o.outWidth*o.outHeight/o.inSampleSize/o.inSampleSize>6000000)o.inSampleSize*=2;
        o.inJustDecodeBounds=false;
        return BitmapFactory.decodeByteArray(b,0,b.length,o);
    }
    void saveAs(JSONObject file){
        String name=file.optString("name","download");
        String ext=name.substring(name.lastIndexOf('.')+1).toLowerCase(Locale.ROOT);
        String mime=android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
        if(mime==null&&name.lastIndexOf('.')<0){mime="image/png";name+=".png";}
        a.download=file;a.downloadLink=a.sync.link;
        try{
        a.startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
            .setType(mime==null?"application/octet-stream":mime).putExtra(Intent.EXTRA_TITLE,name),13);
        }catch(ActivityNotFoundException e){a.download=null;a.downloadLink=null;a.info("没有可用的文件保存应用");}
    }
    void save(JSONObject file,Uri uri){
        Link link=a.sync.link;
        a.sync.io.execute(()->{
            try{
                if(link==null||a.sync.link!=link)return;
                byte[] data=link.media(file.getString("id"));if(a.sync.link!=link)return;
                try(OutputStream out=a.getContentResolver().openOutputStream(uri)){out.write(data);}
                a.runOnUiThread(()->a.info("已保存"));
            }catch(Exception e){a.runOnUiThread(()->a.info("文件不可用，请检查共享状态"));}
        });
    }
}

