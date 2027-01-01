package org.furrysoftwarefoundation.fumokeyboard

import org.furrysoftwarefoundation.fumokeyboard.R
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.InputType
import android.text.TextUtils
import android.view.KeyEvent
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedText
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.view.inputmethod.SurroundingText
import androidx.activity.ComponentActivity
import java.lang.ref.WeakReference
import org.furrysoftwarefoundation.fumokeyboard.bridge.RustKeyboardView
import org.furrysoftwarefoundation.fumokeyboard.core.*
import org.furrysoftwarefoundation.fumokeyboard.data.ClipboardHistory
import org.furrysoftwarefoundation.fumokeyboard.settings.nativeKeyboardPalette
import uniffi.ime_render.Document
import uniffi.ime_render.DocumentListener
import uniffi.ime_render.DocumentSelection
import uniffi.ime_render.SurfaceMode

/** Rust draws and owns the document. Android adapts its standard editor protocol. */
class ClipboardEditorActivity : ComponentActivity() {
    private lateinit var document:Document
    private lateinit var editor:DocumentView
    private var destroyed=false
    override fun onCreate(savedInstanceState:Bundle?) {
        super.onCreate(savedInstanceState)
        document=Document(savedInstanceState?.getString("draft") ?: intent.getStringExtra("clip_text").orEmpty())
        if(savedInstanceState!=null)document.setSelection(savedInstanceState.getInt("selectionStart"),savedInstanceState.getInt("selectionEnd"))
        val clipId=intent.getStringExtra("clip_id")
        editor=DocumentView(this,document) {action->when(action) {
            KeyAction.DocumentSave->if(document.snapshot().text.isNotBlank()) {
                ClipboardHistory(createDeviceProtectedStorageContext()).edit(clipId,document.snapshot().text)
                closeEditor()
            }
            KeyAction.DocumentCancel->closeEditor()
            else->Unit
        }}
        document.setListener(SelectionListener(editor))
        editor.attachDocument(document)
        val dark=resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK==android.content.res.Configuration.UI_MODE_NIGHT_YES
        editor.render(KeyboardUiState(KeyboardProfile(),darkTheme=dark,languageLabel=if(clipId==null) getString(R.string.ui_add_clip) else getString(R.string.ui_edit_clip)),
            colors=nativeKeyboardPalette(this,dark),surfaceMode=SurfaceMode.CLIPBOARD_EDITOR)
        setContentView(editor)
        editor.requestFocus()
        editor.post {if(!destroyed)getSystemService(InputMethodManager::class.java).showSoftInput(editor,InputMethodManager.SHOW_IMPLICIT)}
    }
    override fun onSaveInstanceState(outState:Bundle) {
        outState.putString("draft",document.snapshot().text)
        val selection=document.selection();outState.putInt("selectionStart",selection.selectionStart.toInt());outState.putInt("selectionEnd",selection.selectionEnd.toInt())
        super.onSaveInstanceState(outState)
    }
    // Keep the framework's predictive cross-activity Back callback. A legacy
    // always-enabled callback consumed that gesture before Android could preview
    // the previous screen. Exit bookkeeping applies to toolbar and system Back.
    override fun finish() {
        createDeviceProtectedStorageContext().getSharedPreferences("clipboard_ui",MODE_PRIVATE).edit().putBoolean("return_to_clips",true).apply()
        super.finish()
    }
    private fun closeEditor() = finish()
    override fun onDestroy() {
        destroyed=true;editor.disposeConnection();document.setListener(null);editor.close();document.close();super.onDestroy()
    }
    private class SelectionListener(view:DocumentView):DocumentListener {
        private val weak=WeakReference(view)
        override fun selectionChanged(selection:DocumentSelection) {weak.get()?.nativeSelectionChanged(selection)}
    }
}

private class DocumentView(context:Context,private val document:Document,onAction:(KeyAction)->Unit):RustKeyboardView(context,onAction=onAction) {
    private val main=Handler(Looper.getMainLooper())
    private val imm=context.getSystemService(InputMethodManager::class.java)
    private var active=true
    private var batchDepth=0
    private var lastRevision=0UL
    private var pending=false
    private var monitorToken:Int?=null
    init {
        isFocusable=true;isFocusableInTouchMode=true
        setOnFocusChangeListener {_,focused->if(active)document.setFocused(focused)}
    }
    fun disposeConnection() {active=false;monitorToken=null}
    fun nativeSelectionChanged(selection:DocumentSelection) {
        main.post {
            if(!active||selection.revision<=lastRevision)return@post
            if(!pending) {pending=true;main.post {pending=false;if(active&&batchDepth==0)publishSelection()}}
        }
    }
    private fun publishSelection() {
        if(!active)return
        val selection=document.selection()
        if(selection.revision<=lastRevision)return
        lastRevision=selection.revision
        imm.updateSelection(this,selection.selectionStart.toInt(),selection.selectionEnd.toInt(),selection.composingStart,selection.composingEnd)
        monitorToken?.let {imm.updateExtractedText(this,it,extracted())}
    }
    private fun extracted():ExtractedText {
        val snapshot=document.snapshot()
        return ExtractedText().apply {
            text=snapshot.text;startOffset=0;partialStartOffset=-1;partialEndOffset=-1
            selectionStart=snapshot.selection.selectionStart.toInt();selectionEnd=snapshot.selection.selectionEnd.toInt();flags=0
        }
    }
    override fun onCheckIsTextEditor()=true
    override fun onCreateInputConnection(info:EditorInfo):InputConnection {
        val selection=document.selection()
        info.inputType=InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
        info.imeOptions=EditorInfo.IME_ACTION_NONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        info.initialSelStart=selection.selectionStart.toInt();info.initialSelEnd=selection.selectionEnd.toInt()
        info.setInitialSurroundingText(document.snapshot().text)
        return object:BaseInputConnection(this,true) {
            // The native document is authoritative; no shadow Editable exists.
            override fun getEditable():Editable?=null
            override fun getHandler():Handler=main
            override fun beginBatchEdit():Boolean {batchDepth++;return active}
            override fun endBatchEdit():Boolean {
                batchDepth=(batchDepth-1).coerceAtLeast(0);if(batchDepth==0)publishSelection();return batchDepth>0
            }
            override fun commitText(text:CharSequence,newCursorPosition:Int):Boolean {
                if(!active)return false;document.commitText(text.toString(),newCursorPosition);return true
            }
            override fun setComposingText(text:CharSequence,newCursorPosition:Int):Boolean {
                if(!active)return false;document.setComposingText(text.toString(),newCursorPosition);return true
            }
            override fun setComposingRegion(start:Int,end:Int):Boolean {
                if(!active)return false;document.setComposingRegion(start,end);return true
            }
            override fun finishComposingText():Boolean {if(!active)return false;document.finishComposition();return true}
            override fun setSelection(start:Int,end:Int):Boolean {
                if(!active||start<0||end<0)return false;document.setSelection(start,end);return true
            }
            override fun deleteSurroundingText(beforeLength:Int,afterLength:Int):Boolean {
                if(!active||beforeLength<0||afterLength<0)return false
                document.deleteSurroundingText(beforeLength.toUInt(),afterLength.toUInt());return true
            }
            override fun deleteSurroundingTextInCodePoints(beforeLength:Int,afterLength:Int):Boolean {
                if(!active||beforeLength<0||afterLength<0)return false
                document.deleteSurroundingCodepoints(beforeLength.toUInt(),afterLength.toUInt());return true
            }
            override fun getTextBeforeCursor(length:Int,flags:Int):CharSequence? =
                if(active)document.textBeforeCursor(length.coerceAtLeast(0).toUInt())else null
            override fun getTextAfterCursor(length:Int,flags:Int):CharSequence? =
                if(active)document.textAfterCursor(length.coerceAtLeast(0).toUInt())else null
            override fun getSelectedText(flags:Int):CharSequence?=if(active)document.selectedText().takeIf {it.isNotEmpty()}else null
            override fun getSurroundingText(beforeLength:Int,afterLength:Int,flags:Int):SurroundingText? {
                if(!active||beforeLength<0||afterLength<0)return null
                val text=document.surroundingText(beforeLength.toUInt(),afterLength.toUInt())
                return SurroundingText(text.text,text.selectionStart.toInt(),text.selectionEnd.toInt(),text.offset.toInt())
            }
            override fun getExtractedText(request:ExtractedTextRequest?,flags:Int):ExtractedText? {
                if(!active)return null
                if(flags and InputConnection.GET_EXTRACTED_TEXT_MONITOR!=0)monitorToken=request?.token
                return extracted()
            }
            override fun getCursorCapsMode(reqModes:Int):Int {
                if(!active)return 0
                val before=document.textBeforeCursor(1024U);return TextUtils.getCapsMode(before,before.length,reqModes)
            }
            override fun clearMetaKeyStates(states:Int)=active
            override fun performEditorAction(actionCode:Int):Boolean {
                if(!active)return false
                if(actionCode==EditorInfo.IME_ACTION_DONE){imm.hideSoftInputFromWindow(windowToken,0);return true}
                document.commitText("\n",1);return true
            }
            override fun sendKeyEvent(event:KeyEvent):Boolean {
                if(!active)return false
                if(event.action!=KeyEvent.ACTION_DOWN)return true
                when(event.keyCode) {
                    KeyEvent.KEYCODE_DEL->{if(document.selectedText().isNotEmpty())document.replaceSelection("")else document.deleteSurroundingCodepoints(1U,0U)}
                    KeyEvent.KEYCODE_FORWARD_DEL->{if(document.selectedText().isNotEmpty())document.replaceSelection("")else document.deleteSurroundingCodepoints(0U,1U)}
                    KeyEvent.KEYCODE_ENTER->document.commitText("\n",1)
                    KeyEvent.KEYCODE_TAB->document.commitText("\t",1)
                    KeyEvent.KEYCODE_DPAD_LEFT,KeyEvent.KEYCODE_DPAD_RIGHT->{
                        document.moveCursor(if(event.keyCode==KeyEvent.KEYCODE_DPAD_LEFT)-1 else 1,event.isShiftPressed)
                    }
                    else->{val codepoint=event.unicodeChar;if(codepoint==0)return false;document.commitText(String(Character.toChars(codepoint)),1)}
                }
                return true
            }
            override fun performContextMenuAction(id:Int):Boolean {
                if(!active)return false
                val clipboard=context.getSystemService(ClipboardManager::class.java)
                when(id) {
                    android.R.id.selectAll->document.selectAll()
                    android.R.id.copy,android.R.id.cut->{
                        val selected=document.selectedText();if(selected.isEmpty())return false
                        clipboard.setPrimaryClip(ClipData.newPlainText(context.getString(R.string.ui_clipboard_text),selected))
                        if(id==android.R.id.cut)document.replaceSelection("")
                    }
                    android.R.id.paste,android.R.id.pasteAsPlainText->{
                        val clip=clipboard.primaryClip ?: return false
                        document.replaceSelection(clip.getItemAt(0).coerceToText(context).toString())
                    }
                    else->return false
                }
                return true
            }
            override fun closeConnection() {if(active)document.finishComposition();monitorToken=null;super.closeConnection()}
        }
    }
}
