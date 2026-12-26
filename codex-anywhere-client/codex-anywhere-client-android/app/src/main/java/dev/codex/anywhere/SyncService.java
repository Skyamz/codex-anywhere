package dev.codex.anywhere;

import android.app.*;
import android.content.*;
import android.os.*;

public final class SyncService extends Service {
    Sync sync;
    NotificationManager nm;
    private Notification notification(boolean complete){
        PendingIntent tap=PendingIntent.getActivity(this,0,new Intent(this,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder b=new Notification.Builder(this,complete?"reply":"sync")
                .setSmallIcon(R.drawable.notify).setContentTitle("Codex Anywhere")
                .setContentText(complete?"回复已完成，点按查看":"后台同步已开启")
                .setVisibility(Notification.VISIBILITY_PRIVATE).setContentIntent(tap)
                .setOngoing(!complete).setAutoCancel(complete);
        if(!complete)b.addAction(new Notification.Action.Builder(null,"停止后台同步",PendingIntent.getService(this,1,new Intent(this,SyncService.class).setAction("stop"),PendingIntent.FLAG_IMMUTABLE)).build());
        return b.build();
    }
    public void onCreate(){
        super.onCreate();
        nm=getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel("sync","后台同步",NotificationManager.IMPORTANCE_LOW));
        nm.createNotificationChannel(new NotificationChannel("reply","回复完成",NotificationManager.IMPORTANCE_DEFAULT));
        sync=Sync.get(this);
    }
    public int onStartCommand(Intent intent,int flags,int startId){
        if(intent!=null&&"stop".equals(intent.getAction())){stopSelf();return START_NOT_STICKY;}
        startForeground(11,notification(false));sync.service=this;sync.wake();
        return START_NOT_STICKY;
    }
    void finished(){nm.notify(12,notification(true));}
    public void onTimeout(int id,int type){stopSelf();}
    public void onDestroy(){sync.service=null;sync.wake();super.onDestroy();}
    public IBinder onBind(Intent i){return null;}
}
